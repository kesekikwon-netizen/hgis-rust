//! Read-only XML parser for QGIS `.qgs` project snapshots (`ORDER.yaml` S3-8-FIX1).
//!
//! Secret-safe (zero raw XML token interpolation in errors), bounded against O(K^2) attribute
//! bombs and deep nesting, and strictly anchored to QGIS `.qgs` hierarchy.
//! C++ refs: `target/cpp-ref/src/core/LayoutService.cpp:1172-1194`,
//! `target/cpp-ref/src/core/SubmitReadme.cpp:68-90`,
//! `target/cpp-ref/src/app/MainWindowSession.cpp:160-230`.

use std::collections::HashMap;

use quick_xml::events::{BytesStart, Event};
use quick_xml::Reader;

use super::{
    WorkspaceLayerEntry, WorkspaceSnapshot, MAX_ATTRS_PER_ELEMENT, MAX_UNCOMPRESSED_QGS_BYTES,
};

const MAX_XML_DEPTH: usize = 256;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tag {
    Qgis, ProjectCrs, ProjectLayers, MapLayer, Srs, SpatialRefSys, AuthId,
    Id, LayerName, Datasource, Provider, LayerOpacity, Pipe, RasterRenderer,
    LayerTreeGroup, LayerTreeLayer, Layouts, Layout, LayoutItem, Other,
}

impl Tag {
    fn from_bytes(b: &[u8]) -> Self {
        match b {
            b"qgis" => Self::Qgis, b"projectCrs" => Self::ProjectCrs,
            b"projectlayers" => Self::ProjectLayers, b"maplayer" => Self::MapLayer,
            b"srs" => Self::Srs, b"spatialrefsys" => Self::SpatialRefSys,
            b"authid" => Self::AuthId, b"id" => Self::Id,
            b"layername" => Self::LayerName, b"datasource" => Self::Datasource,
            b"provider" => Self::Provider, b"layerOpacity" => Self::LayerOpacity,
            b"pipe" => Self::Pipe, b"rasterrenderer" => Self::RasterRenderer,
            b"layer-tree-group" => Self::LayerTreeGroup, b"layer-tree-layer" => Self::LayerTreeLayer,
            b"Layouts" => Self::Layouts, b"Layout" => Self::Layout,
            b"LayoutItem" => Self::LayoutItem, _ => Self::Other,
        }
    }
}

#[derive(Default)]
struct RawLayer {
    id: String, name: String, source: String, provider: String,
    opacity: Option<f32>, raster_opacity: Option<f32>, srs_authid: Option<String>,
}

#[derive(Clone, Copy)]
enum TextTarget { ProjectAuthId, LayerId, LayerName, LayerSource, LayerProvider, LayerOpacity, LayerSrsAuthId }

#[derive(Default)]
struct ParseState {
    stack: Vec<Tag>,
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
/// Never touches disk or network and never echoes raw XML tokens in error strings.
///
/// # Errors
/// Returns a static ASCII English reason if `xml_bytes` is oversized, invalid UTF-8, or malformed.
pub fn parse_workspace_snapshot(xml_bytes: &[u8]) -> Result<WorkspaceSnapshot, String> {
    if (xml_bytes.len() as u64) > MAX_UNCOMPRESSED_QGS_BYTES {
        return Err(format!("workspace .qgs exceeds maximum allowed size ({MAX_UNCOMPRESSED_QGS_BYTES} bytes)"));
    }
    let xml_bytes = xml_bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(xml_bytes);
    let xml = std::str::from_utf8(xml_bytes)
        .map_err(|_| "malformed .qgs XML: invalid UTF-8 encoding".to_owned())?;
    let mut reader = Reader::from_str(xml);
    let mut state = ParseState::default();

    loop {
        match reader.read_event().map_err(|e| map_xml_err(&e))? {
            Event::Start(e) => state.on_open(&e, false)?,
            Event::Empty(e) => state.on_open(&e, true)?,
            Event::End(_) => state.on_end()?,
            Event::Text(t) => {
                if state.stack.is_empty() && !t.as_ref().iter().all(u8::is_ascii_whitespace) {
                    return Err("malformed .qgs XML: text outside root element".to_owned());
                }
                if state.captures_depth() {
                    let s = t.unescape().map_err(|e| map_xml_err(&e))?;
                    state.push_text(&s);
                }
            }
            Event::CData(c) => {
                if state.stack.is_empty() {
                    return Err("malformed .qgs XML: content outside root element".to_owned());
                }
                if state.captures_depth() {
                    let s = c.decode().map_err(|_| "malformed .qgs XML: invalid UTF-8 encoding".to_owned())?;
                    state.push_text(&s);
                }
            }
            Event::Decl(_) | Event::DocType(_) if !state.stack.is_empty() || state.roots > 0 => {
                return Err("malformed .qgs XML: declaration after root element".to_owned());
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
        if let Some((_, _, ref mut buf)) = self.active_text { buf.push_str(s); }
    }

    fn on_open(&mut self, e: &BytesStart<'_>, is_empty: bool) -> Result<(), String> {
        let tag = Tag::from_bytes(e.name().as_ref());
        let depth = self.stack.len();
        if depth == 0 {
            if self.roots > 0 { return Err("malformed .qgs XML: multiple root elements".to_owned()); }
            if tag != Tag::Qgis { return Err("malformed .qgs XML: root element must be <qgis>".to_owned()); }
            self.roots = 1;
        } else if depth >= MAX_XML_DEPTH {
            return Err("malformed .qgs XML: nesting depth exceeds limit".to_owned());
        }

        let is_layout = depth == 2 && self.stack[1] == Tag::Layouts && tag == Tag::Layout;
        let is_layout_item = self.user_sheet_depth.is_some_and(|d| depth == d + 1) && tag == Tag::LayoutItem;
        let parent_is_tree = !self.tree_group_checked.is_empty() && self.stack.last() == Some(&Tag::LayerTreeGroup);
        let is_root_tree = depth == 1 && tag == Tag::LayerTreeGroup;
        let is_nested_tree = parent_is_tree && tag == Tag::LayerTreeGroup;
        let is_tree_layer = parent_is_tree && tag == Tag::LayerTreeLayer;
        let is_raster = self.current_layer.is_some() && depth == 4 && self.stack[3] == Tag::Pipe && tag == Tag::RasterRenderer;

        let (mut id, mut name, mut checked, mut opacity, mut is_user_sheet) = (None, None, None, None, false);
        let mut attrs = e.attributes();
        attrs.with_checks(false);
        for (idx, attr) in attrs.enumerate() {
            if idx >= MAX_ATTRS_PER_ELEMENT {
                return Err("malformed .qgs XML: too many attributes on element".to_owned());
            }
            let attr = attr.map_err(|_| "malformed .qgs XML: invalid attribute".to_owned())?;
            match attr.key.as_ref() {
                b"name" if is_layout => is_user_sheet |= attr.unescape_value().map_err(|err| map_xml_err(&err))? == "user_sheet",
                b"type" if is_layout_item => self.user_sheet_has_map |= attr.unescape_value().map_err(|err| map_xml_err(&err))? == "65639",
                b"checked" if is_nested_tree || is_tree_layer => checked = Some(attr.unescape_value().map_err(|err| map_xml_err(&err))?.into_owned()),
                b"id" if is_tree_layer => id = Some(attr.unescape_value().map_err(|err| map_xml_err(&err))?.into_owned()),
                b"name" if is_tree_layer => name = Some(attr.unescape_value().map_err(|err| map_xml_err(&err))?.into_owned()),
                b"opacity" if is_raster => opacity = parse_opacity(&attr.unescape_value().map_err(|err| map_xml_err(&err))?),
                _ => {}
            }
        }

        if is_user_sheet {
            self.has_user_sheet_layout = true;
            if !is_empty && self.user_sheet_depth.is_none() { self.user_sheet_depth = Some(depth); }
        }
        if (is_root_tree || is_nested_tree) && !is_empty {
            self.tree_group_depths.push(depth);
            // Root <layer-tree-group> has no checkbox in QGIS; ignore any checked attribute on it.
            self.tree_group_checked.push(is_root_tree || checked.as_deref() != Some("Qt::Unchecked"));
        }
        if is_tree_layer {
            if let Some(layer_id) = id.filter(|s| !s.is_empty()) {
                let vis = checked.as_deref() != Some("Qt::Unchecked") && self.tree_group_checked.iter().all(|&c| c);
                self.tree_layers.insert(layer_id, (vis, name.filter(|s| !s.is_empty())));
            }
        }
        if let (Some(op), Some(layer)) = (opacity, self.current_layer.as_mut()) { layer.raster_opacity = Some(op); }
        if !is_empty {
            if depth == 2 && self.stack[1] == Tag::ProjectLayers && tag == Tag::MapLayer {
                self.current_layer_depth = Some(depth);
                self.current_layer = Some(RawLayer::default());
            }
            self.stack.push(tag);
            if let Some(target) = self.classify_text_target() {
                self.active_text = Some((self.stack.len(), target, String::new()));
            }
        }
        Ok(())
    }

    fn classify_text_target(&self) -> Option<TextTarget> {
        let len = self.stack.len();
        if len == 4 && self.stack[1] == Tag::ProjectCrs && self.stack[2] == Tag::SpatialRefSys && self.stack[3] == Tag::AuthId {
            return Some(TextTarget::ProjectAuthId);
        }
        self.current_layer.as_ref()?;
        match len {
            4 => match self.stack[3] {
                Tag::Id => Some(TextTarget::LayerId),
                Tag::LayerName => Some(TextTarget::LayerName),
                Tag::Datasource => Some(TextTarget::LayerSource),
                Tag::Provider => Some(TextTarget::LayerProvider),
                Tag::LayerOpacity => Some(TextTarget::LayerOpacity),
                _ => None,
            },
            6 if self.stack[3] == Tag::Srs && self.stack[4] == Tag::SpatialRefSys && self.stack[5] == Tag::AuthId => {
                Some(TextTarget::LayerSrsAuthId)
            }
            _ => None,
        }
    }

    fn on_end(&mut self) -> Result<(), String> {
        if self.captures_depth() {
            if let Some((_, target, text)) = self.active_text.take() { self.commit_text(target, text); }
        }
        if self.stack.pop().is_none() { return Err("malformed .qgs XML: unexpected closing tag".to_owned()); }
        let closed = self.stack.len();
        if self.user_sheet_depth == Some(closed) { self.user_sheet_depth = None; }
        if self.tree_group_depths.last() == Some(&closed) {
            self.tree_group_depths.pop();
            self.tree_group_checked.pop();
        }
        if self.current_layer_depth == Some(closed) {
            self.current_layer_depth = None;
            if let Some(layer) = self.current_layer.take() { self.raw_layers.push(layer); }
        }
        Ok(())
    }

    fn commit_text(&mut self, target: TextTarget, text: String) {
        if matches!(target, TextTarget::ProjectAuthId) { self.project_epsg = parse_epsg_authid(&text); return; }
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
                id: raw.id, name, source: raw.source, provider: raw.provider,
                visible: tree.is_none_or(|(vis, _)| *vis),
                opacity: (raw.opacity.unwrap_or(1.0) * raw.raster_opacity.unwrap_or(1.0)).clamp(0.0, 1.0),
                srs_authid: raw.srs_authid,
            }
        }).collect();
        WorkspaceSnapshot {
            project_epsg: self.project_epsg, layers,
            has_user_sheet_layout: self.has_user_sheet_layout, user_sheet_has_map: self.user_sheet_has_map,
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

fn map_xml_err(err: &quick_xml::Error) -> String {
    match err {
        quick_xml::Error::Io(_) => "malformed .qgs XML: i/o error",
        quick_xml::Error::Syntax(_) => "malformed .qgs XML: syntax error",
        quick_xml::Error::IllFormed(_) => "malformed .qgs XML: ill-formed structure",
        quick_xml::Error::InvalidAttr(_) => "malformed .qgs XML: invalid attribute",
        quick_xml::Error::Encoding(_) => "malformed .qgs XML: invalid encoding",
        quick_xml::Error::Escape(_) => "malformed .qgs XML: invalid entity escape",
        quick_xml::Error::Namespace(_) => "malformed .qgs XML: invalid namespace",
    }
    .to_owned()
}
