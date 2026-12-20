//! Pictures of the user — a scanned plan, a photo, a GeoTIFF — opened through GDAL as the C++ opens them
//! (`QgsRasterLayer(path, title, "gdal")`, `target/cpp-ref/src/app/MainWindow.cpp:2887`), world files included:
//! what the file is, and the part one view of the map needs, read at the size it is shown at. QGIS reads the
//! visible part of a raster at screen resolution; a scanned plan of some ten thousand pixels a side does not fit
//! one texture.

use std::path::Path;

use gdal::raster::ResampleAlg;
use gdal::Dataset;

use crate::EngineError;

#[cfg(test)]
#[path = "picture_tests.rs"]
mod tests;

/// What a picture file is.
#[derive(Debug, Clone, PartialEq)]
pub struct PictureInfo {
    pub width: usize,
    pub height: usize,
    /// Bands of colour: 1 grey (or the colours of its table), 2 grey and alpha, 3 RGB, 4 RGBA.
    pub bands: usize,
    /// Where its pixels lie, GDAL's order: `x = t[0] + col·t[1] + row·t[2]`, `y = t[3] + col·t[4] + row·t[5]`, from the
    /// file or its world file; none when it has neither.
    pub transform: Option<[f64; 6]>,
    /// The CRS the file names by an EPSG code.
    pub epsg: Option<u32>,
}

fn named(file: &Path, e: &dyn std::fmt::Display) -> EngineError {
    EngineError(format!("{}: {e}", file.display()))
}

/// What GDAL knows of the picture.
///
/// # Errors
/// GDAL cannot open the file as a raster, or it has no band.
pub fn picture_info(path: &Path) -> Result<PictureInfo, EngineError> {
    let dataset = Dataset::open(path).map_err(|e| named(path, &e))?;
    let bands = dataset.raster_count();
    if bands == 0 {
        return Err(named(path, &"the file holds no band"));
    }
    let (width, height) = dataset.raster_size();
    let mut epsg = dataset
        .spatial_ref()
        .ok()
        .as_ref()
        .and_then(crate::spatial_ref_epsg);
    // Retain the persisted work CRS on reload; C++ writes this PRJ (GeorefService.cpp:252-265,304).
    // A corrupt or unreadable sidecar `.prj` falls back to `epsg: None` instead of failing the raster.
    if epsg.is_none() && path.with_extension("prj").is_file() {
        epsg = std::fs::read_to_string(path.with_extension("prj"))
            .ok()
            .and_then(|wkt| {
                let trimmed = wkt.trim();
                if trimmed.is_empty() {
                    return None;
                }
                gdal::spatial_ref::SpatialRef::from_esri(trimmed)
                    .or_else(|_| gdal::spatial_ref::SpatialRef::from_wkt(trimmed))
                    .ok()
            })
            .as_ref()
            .and_then(crate::spatial_ref_epsg);
    }
    Ok(PictureInfo { width, height, bands, transform: dataset.geo_transform().ok(), epsg })
}

/// The pixels of `window` (`[col, row, cols, rows]` of the file) read at `size` (`[width, height]`).
/// Downsampling non-palette rasters uses `GRIORA_Average` (`target/cpp-ref/src/core/GeorefPixelWindow.cpp:36-41`)
/// so thin scanned ink lines do not vanish; 1:1, upsampled, and palette-indexed reads stay nearest-neighbour.
/// Straight RGBA, rows from the top.
///
/// # Errors
/// GDAL cannot open the file or read the window.
pub fn read_picture(path: &Path, window: [usize; 4], size: [usize; 2]) -> Result<Vec<u8>, EngineError> {
    let dataset = Dataset::open(path).map_err(|e| named(path, &e))?;
    let offset = (isize::try_from(window[0]).map_err(|e| named(path, &e))?, isize::try_from(window[1]).map_err(|e| named(path, &e))?);
    let bands = dataset.raster_count();
    let has_palette = bands > 0
        && bands < 3
        && dataset.rasterband(1).ok().is_some_and(|b| b.color_table().is_some());
    let downsampling = size[0] < window[2] || size[1] < window[3];
    let resample = if !has_palette && downsampling {
        ResampleAlg::Average
    } else {
        ResampleAlg::NearestNeighbour
    };
    let read = |index: usize| -> Result<Vec<u8>, EngineError> {
        let band = dataset.rasterband(index).map_err(|e| named(path, &e))?;
        let buffer = band.read_as::<u8>(offset, (window[2], window[3]), (size[0], size[1]), Some(resample)).map_err(|e| named(path, &e))?;
        Ok(buffer.into_shape_and_vec().1)
    };
    let mut rgba = vec![255_u8; size[0] * size[1] * 4];
    if bands >= 3 {
        let (red, green, blue) = (read(1)?, read(2)?, read(3)?);
        let alpha = if bands >= 4 { Some(read(4)?) } else { None };
        for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            pixel[..3].copy_from_slice(&[red[i], green[i], blue[i]]);
            pixel[3] = alpha.as_ref().map_or(255, |a| a[i]);
        }
    } else {
        let grey = read(1)?;
        let alpha = if bands == 2 { Some(read(2)?) } else { None };
        // A band of indexes is drawn in the colours of its table.
        let table = dataset.rasterband(1).ok().and_then(|band| {
            let colours = band.color_table()?;
            Some((0..256).map(|i| colours.entry_as_rgb(i).map_or([0, 0, 0, 255], |c| [c.r, c.g, c.b, c.a].map(|v| u8::try_from(v.clamp(0, 255)).unwrap_or(255)))).collect::<Vec<[u8; 4]>>())
        });
        for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let value = grey[i];
            let colour = table.as_ref().map_or([value, value, value, 255], |t| t[usize::from(value)]);
            pixel.copy_from_slice(&colour);
            if let Some(a) = &alpha {
                pixel[3] = a[i];
            }
        }
    }
    Ok(rgba)
}
