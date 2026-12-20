//! Read-only XML parser for QGIS `.qgs` project snapshots (`ORDER.yaml` S3-8).
//!
//! C++ refs: `target/cpp-ref/src/core/LayoutService.cpp:1172-1194`,
//! `target/cpp-ref/src/core/SubmitReadme.cpp:68-90`,
//! `target/cpp-ref/src/app/MainWindowSession.cpp:160-230`.

use std::collections::HashMap;
use std::fmt::Display;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

const MAX_XML_DEPTH: usize = 256;

/// Single map layer entry parsed read-only from `<projectlayers>` and `<layer-tree-group>`.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceLayerEntry {
    pub id: String,
    pub name: String,
    pub source: String,
    pub provider: String,
    pub visible: bool,
    pub opacity: f32,
    pub srs_authid: Option<String>,
}

/// Read-only structural summary of a QGIS `.qgs` project XML document.
#[derive(Debug, Clone, PartialEq)]
pub struct WorkspaceSnapshot {
    pub project_epsg: Option<u32>,
    pub layers: Vec<WorkspaceLayerEntry>,
    pub has_user_sheet_layout: bool,
    pub user_sheet_has_map: bool,
}

#[derive(Default)]
struct RawLayer {
    id: String,
    name: String,
    source: String,
    provider: String,
    opacity: Option<f32>,
    raster_opacity: Option<f32>,
    srs_authid: Option<String>,
}

#[derive(Clone, Copy)]
enum TextTarget { ProjectAuthId, LayerId, LayerName, LayerSource, LayerProvider, LayerOpacity, LayerSrsAuthId }

#[derive(Default)]
struct ParseState {
    stack: Vec<Vec<u8>>,
    roots: usize,
    project_epsg: Option<u32>,
    user_sheet_depth: Option<usize>,
    has_user_sheet_layout: bool,
    user_sheet_has_map: bool,
    tree_group_depths: Vec<usize>,
    tree_group_checked: Vec<bool>,
    tree_layers: HashMap<String, (bool, Option<String>)>,
    current_layer_depth: Option<usize>,
    current_layer: Option<RawLayer>,
    raw_layers: Vec<RawLayer>,
    active_text: Option<(usize, TextTarget, String)>,
}

/// Parses a QGIS `.qgs` XML document into a read-only [`WorkspaceSnapshot`].
/// Never touches disk or network for external or unknown layer providers.
///
/// # Errors
/// Returns an ASCII English reason if `xml_bytes` is not valid UTF-8 or is not well-formed XML.
pub fn parse_workspace_snapshot(xml_bytes: &[u8]) -> Result<WorkspaceSnapshot, String> {
    let xml_bytes = xml_bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(xml_bytes);
    let xml = std::str::from_utf8(xml_bytes).map_err(|e| ascii_err("malformed .qgs XML encoding", &e))?;
    let mut reader = Reader::from_str(xml);
    let mut state = ParseState::default();

    loop {
        match reader.read_event().map_err(|e| ascii_err("malformed .qgs XML", &e))? {
            Event::Start(e) => state.on_open(&e, false)?,
            Event::Empty(e) => state.on_open(&e, true)?,
            Event::End(_) => state.on_end()?,
            Event::Text(t) => {
                if state.stack.is_empty() && !t.as_ref().iter().all(u8::is_ascii_whitespace) {
                    return Err("malformed .qgs XML: text outside root element".to_owned());
                }
                if state.captures_depth() {
                    let s = t.unescape().map_err(|e| ascii_err("malformed .qgs XML text", &e))?;
                    state.push_text(&s);
                }
            }
            Event::CData(c) => {
                if state.stack.is_empty() {
                    return Err("malformed .qgs XML: content outside root element".to_owned());
                }
                if state.captures_depth() {
                    let s = c.decode().map_err(|e| ascii_err("malformed .qgs XML CDATA", &e))?;
                    state.push_text(&s);
                }
            }
            Event::Decl(_) | Event::DocType(_) if !state.stack.is_empty() => {
                return Err("malformed .qgs XML: declaration inside element".to_owned());
            }
            Event::Decl(_) | Event::DocType(_) | Event::PI(_) | Event::Comment(_) => {}
            Event::Eof => {
                if !state.stack.is_empty() {
                    return Err("malformed .qgs XML: unclosed element".to_owned());
                }
                if state.roots != 1 {
                    return Err("malformed .qgs XML: missing root element".to_owned());
                }
                break;
            }
        }
    }
    Ok(state.into_snapshot())
}

impl ParseState {
    fn captures_depth(&self) -> bool {
        self.active_text.as_ref().is_some_and(|(d, _, _)| *d == self.stack.len())
    }

    fn push_text(&mut self, s: &str) {
        if let Some((_, _, ref mut buf)) = self.active_text {
            buf.push_str(s);
        }
    }

    fn on_open(&mut self, e: &BytesStart<'_>, is_empty: bool) -> Result<(), String> {
        if self.stack.is_empty() {
            self.roots += 1;
            if self.roots > 1 {
                return Err("malformed .qgs XML: multiple root elements".to_owned());
            }
        } else if !is_empty && self.stack.len() >= MAX_XML_DEPTH {
            return Err("malformed .qgs XML: nesting depth exceeds limit".to_owned());
        }

        let tag = e.name();
        let tag_bytes = tag.as_ref();
        let depth = self.stack.len();
        let is_layout = self.stack.last().is_some_and(|p| p.as_slice() == b"Layouts") && tag_bytes == b"Layout";
        let is_layout_item = self.user_sheet_depth.is_some() && tag_bytes == b"LayoutItem";
        // Track only the project's top-level <layer-tree-group>, ignoring layout legend trees.
        let is_tree_group = tag_bytes == b"layer-tree-group" && (depth == 1 || !self.tree_group_checked.is_empty());
        let is_tree_layer = !self.tree_group_checked.is_empty() && tag_bytes == b"layer-tree-layer";
        let is_raster = self.current_layer.is_some() && depth == 4 && self.stack[3] == b"pipe" && tag_bytes == b"rasterrenderer";

        let (mut id, mut name, mut checked, mut opacity, mut is_user_sheet) = (None, None, None, None, false);
        for attr in e.attributes() {
            let attr = attr.map_err(|err| ascii_err("malformed .qgs XML attribute", &err))?;
            let val = attr.unescape_value().map_err(|err| ascii_err("malformed .qgs XML attribute value", &err))?;
            match attr.key.as_ref() {
                b"name" if is_layout && val == "user_sheet" => is_user_sheet = true,
                b"type" if is_layout_item && val == "65639" => self.user_sheet_has_map = true,
                b"checked" if is_tree_group || is_tree_layer => checked = Some(val.into_owned()),
                b"id" if is_tree_layer => id = Some(val.into_owned()),
                b"name" if is_tree_layer => name = Some(val.into_owned()),
                b"opacity" if is_raster => opacity = parse_opacity(&val),
                _ => {}
            }
        }

        if is_user_sheet {
            self.has_user_sheet_layout = true;
            if !is_empty && self.user_sheet_depth.is_none() {
                self.user_sheet_depth = Some(depth);
            }
        }
        if is_tree_group && !is_empty {
            self.tree_group_depths.push(depth);
            self.tree_group_checked.push(checked.as_deref() != Some("Qt::Unchecked"));
        }
        if is_tree_layer {
            if let Some(layer_id) = id.filter(|s| !s.is_empty()) {
                let vis = checked.as_deref() != Some("Qt::Unchecked") && self.tree_group_checked.iter().all(|&c| c);
                self.tree_layers.insert(layer_id, (vis, name.filter(|s| !s.is_empty())));
            }
        }
        if let (Some(op), Some(layer)) = (opacity, self.current_layer.as_mut()) {
            layer.raster_opacity = Some(op);
        }
        if !is_empty {
            if depth == 2 && self.stack[1] == b"projectlayers" && tag_bytes == b"maplayer" {
                self.current_layer_depth = Some(depth);
                self.current_layer = Some(RawLayer::default());
            }
            self.stack.push(tag_bytes.to_vec());
            if let Some(target) = self.classify_text_target() {
                self.active_text = Some((self.stack.len(), target, String::new()));
            }
        }
        Ok(())
    }

    fn classify_text_target(&self) -> Option<TextTarget> {
        let len = self.stack.len();
        if len == 4 && self.stack[1] == b"projectCrs" && self.stack[2] == b"spatialrefsys" && self.stack[3] == b"authid" {
            return Some(TextTarget::ProjectAuthId);
        }
        self.current_layer.as_ref()?;
        match len {
            4 => match self.stack[3].as_slice() {
                b"id" => Some(TextTarget::LayerId),
                b"layername" => Some(TextTarget::LayerName),
                b"datasource" => Some(TextTarget::LayerSource),
                b"provider" => Some(TextTarget::LayerProvider),
                b"layerOpacity" => Some(TextTarget::LayerOpacity),
                _ => None,
            },
            6 if self.stack[3] == b"srs" && self.stack[4] == b"spatialrefsys" && self.stack[5] == b"authid" => {
                Some(TextTarget::LayerSrsAuthId)
            }
            _ => None,
        }
    }

    fn on_end(&mut self) -> Result<(), String> {
        if self.captures_depth() {
            if let Some((_, target, text)) = self.active_text.take() {
                self.commit_text(target, text);
            }
        }
        if self.stack.pop().is_none() {
            return Err("malformed .qgs XML: unexpected closing tag".to_owned());
        }
        let closed = self.stack.len();
        if self.user_sheet_depth == Some(closed) {
            self.user_sheet_depth = None;
        }
        if self.tree_group_depths.last() == Some(&closed) {
            self.tree_group_depths.pop();
            self.tree_group_checked.pop();
        }
        if self.current_layer_depth == Some(closed) {
            self.current_layer_depth = None;
            if let Some(layer) = self.current_layer.take() {
                self.raw_layers.push(layer);
            }
        }
        Ok(())
    }

    fn commit_text(&mut self, target: TextTarget, text: String) {
        if matches!(target, TextTarget::ProjectAuthId) {
            self.project_epsg = parse_epsg_authid(&text);
            return;
        }
        let Some(l) = self.current_layer.as_mut() else { return };
        match target {
            TextTarget::LayerId => l.id = text.trim().to_owned(),
            TextTarget::LayerName => l.name = text,
            TextTarget::LayerSource => l.source = text,
            TextTarget::LayerProvider => l.provider = text.trim().to_owned(),
            TextTarget::LayerOpacity => l.opacity = parse_opacity(&text),
            TextTarget::LayerSrsAuthId if !text.trim().is_empty() => l.srs_authid = Some(text.trim().to_owned()),
            TextTarget::ProjectAuthId | TextTarget::LayerSrsAuthId => {}
        }
    }

    fn into_snapshot(self) -> WorkspaceSnapshot {
        let layers = self.raw_layers.into_iter().map(|raw| {
            let tree = self.tree_layers.get(&raw.id);
            let name = if raw.name.is_empty() { tree.and_then(|(_, n)| n.clone()).unwrap_or_default() } else { raw.name };
            WorkspaceLayerEntry {
                id: raw.id,
                name,
                source: raw.source,
                provider: raw.provider,
                visible: tree.is_none_or(|(vis, _)| *vis),
                opacity: raw.opacity.or(raw.raster_opacity).unwrap_or(1.0),
                srs_authid: raw.srs_authid,
            }
        }).collect();
        WorkspaceSnapshot {
            project_epsg: self.project_epsg,
            layers,
            has_user_sheet_layout: self.has_user_sheet_layout,
            user_sheet_has_map: self.user_sheet_has_map,
        }
    }
}

fn parse_epsg_authid(raw: &str) -> Option<u32> {
    let t = raw.trim();
    t.as_bytes().get(..5).is_some_and(|p| p.eq_ignore_ascii_case(b"EPSG:"))
        .then(|| t[5..].trim().parse::<u32>().ok().filter(|&c| c > 0))?
}

fn parse_opacity(raw: &str) -> Option<f32> {
    raw.trim().parse::<f32>().ok().filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0))
}

fn ascii_err(prefix: &str, detail: &impl Display) -> String {
    let full = format!("{prefix}: {detail}");
    if full.is_ascii() { full } else { prefix.to_owned() }
}
