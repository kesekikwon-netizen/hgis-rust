//! Pictures of the user — a scanned plan, a photo, a GeoTIFF — opened through GDAL as the C++ opens them
//! (`QgsRasterLayer(path, title, "gdal")`, `target/cpp-ref/src/app/MainWindow.cpp:2887`), world files included:
//! what the file is, and the part one view of the map needs, read at the size it is shown at. QGIS reads the
//! visible part of a raster at screen resolution; a scanned plan of some ten thousand pixels a side does not fit
//! one texture.

use std::path::Path;

use gdal::raster::{ColorInterpretation, GdalDataType, RasterBand, ResampleAlg};
use gdal::Dataset;

use crate::EngineError;

#[cfg(test)]
#[path = "picture_tests.rs"]
mod tests;

/// Maximum output pixels for a single `read_picture` call (4096 × 4096 × 4 = 64 MiB, `KaAlignImageDetail.cpp:18`).
const MAX_READ_PIXELS: usize = 4096 * 4096;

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

impl PictureInfo {
    /// Reads a full-extent nearest-neighbour RGBA sample capped at `max_size` (e.g. `32 × 32` for
    /// C++ `GeorefService::looksLikePaperScan`, `GeorefService.cpp:530-555`), applying alpha/NoData masks.
    ///
    /// # Errors
    /// GDAL cannot open the file, the raster is empty/non-8-bit, or reading fails.
    pub fn read_sample_nearest(path: &Path, max_size: [usize; 2]) -> Result<Vec<u8>, EngineError> {
        let dataset = Dataset::open(path).map_err(|e| named(path, &e))?;
        let (width, height) = dataset.raster_size();
        if width == 0 || height == 0 || max_size[0] == 0 || max_size[1] == 0 {
            return Err(named(path, &"empty raster or sample size"));
        }
        let sample = [width.min(max_size[0]), height.min(max_size[1])];
        read_from_dataset(&dataset, path, [0, 0, width, height], sample, Some(ResampleAlg::NearestNeighbour))
    }
}

fn named(file: &Path, e: &dyn std::fmt::Display) -> EngineError {
    EngineError(format!("{}: {e}", file.display()))
}

fn nodata_u8(band: &RasterBand<'_>) -> Option<u8> {
    let v = band.no_data_value()?;
    if v.is_finite() && (0.0..=255.0).contains(&v) && (v - v.round()).abs() < 1e-6 {
        u8::try_from(v.round() as i64).ok()
    } else {
        None
    }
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
/// Downsampling non-palette 8-bit rasters uses `GRIORA_Average` (`GeorefPixelWindow.cpp:29-41`) so thin
/// scanned ink lines stay visible; 1:1, upsampled, and palette-indexed reads stay nearest-neighbour.
/// Straight RGBA, rows from the top; NoData and GDAL mask collars become `alpha = 0`.
///
/// # Errors
/// GDAL cannot open the file, bounds/pixel budget are invalid, a band is not 8-bit `UInt8`, or reading fails.
pub fn read_picture(path: &Path, window: [usize; 4], size: [usize; 2]) -> Result<Vec<u8>, EngineError> {
    let dataset = Dataset::open(path).map_err(|e| named(path, &e))?;
    read_from_dataset(&dataset, path, window, size, None)
}

fn read_u8_band(
    band: &RasterBand<'_>,
    path: &Path,
    offset: (isize, isize),
    win: (usize, usize),
    out: (usize, usize),
    resample: ResampleAlg,
) -> Result<Vec<u8>, EngineError> {
    if band.band_type() != GdalDataType::UInt8 {
        return Err(named(path, &"only 8-bit unsigned rasters are supported"));
    }
    let buffer = band
        .read_as::<u8>(offset, win, out, Some(resample))
        .map_err(|e| named(path, &e))?;
    Ok(buffer.into_shape_and_vec().1)
}

fn read_from_dataset(
    dataset: &Dataset,
    path: &Path,
    window: [usize; 4],
    size: [usize; 2],
    forced_resample: Option<ResampleAlg>,
) -> Result<Vec<u8>, EngineError> {
    if window[2] == 0 || window[3] == 0 || size[0] == 0 || size[1] == 0 {
        return Err(named(path, &"empty read window or output size"));
    }
    let bands = dataset.raster_count();
    if bands == 0 {
        return Err(named(path, &"the file holds no band"));
    }
    let (width, height) = dataset.raster_size();
    let end_x = window[0].checked_add(window[2]);
    let end_y = window[1].checked_add(window[3]);
    if end_x.is_none_or(|x| x > width) || end_y.is_none_or(|y| y > height) {
        return Err(named(path, &"read window exceeds raster bounds"));
    }
    let pixels = size[0]
        .checked_mul(size[1])
        .filter(|&n| n <= MAX_READ_PIXELS)
        .ok_or_else(|| named(path, &"output size exceeds 4096x4096 pixel budget"))?;
    let byte_len = pixels.checked_mul(4).ok_or_else(|| named(path, &"output byte length overflow"))?;
    let offset = (
        isize::try_from(window[0]).map_err(|e| named(path, &e))?,
        isize::try_from(window[1]).map_err(|e| named(path, &e))?,
    );
    let win = (window[2], window[3]);
    let out = (size[0], size[1]);

    let band1 = dataset.rasterband(1).map_err(|e| named(path, &e))?;
    let color_table = (bands < 3).then(|| band1.color_table()).flatten();
    let downsampling = size[0] < window[2] || size[1] < window[3];
    let resample = forced_resample.unwrap_or(if color_table.is_none() && downsampling {
        ResampleAlg::Average
    } else {
        ResampleAlg::NearestNeighbour
    });

    // Explicit dataset/band mask (e.g. `.msk`, excluding alpha/all-valid/nodata handled per band).
    let mask_flags = band1.mask_flags().ok();
    let explicit_mask = if mask_flags.as_ref().is_some_and(|f| !f.is_all_valid() && !f.is_alpha() && !f.is_nodata()) {
        band1.open_mask_band().ok().and_then(|mb| {
            mb.read_as::<u8>(offset, win, out, Some(ResampleAlg::NearestNeighbour))
                .ok()
                .map(|b| b.into_shape_and_vec().1)
        })
    } else {
        None
    };

    let mut rgba = vec![255_u8; byte_len];
    if bands >= 3 {
        let band2 = dataset.rasterband(2).map_err(|e| named(path, &e))?;
        let band3 = dataset.rasterband(3).map_err(|e| named(path, &e))?;
        let (red, green, blue) = (
            read_u8_band(&band1, path, offset, win, out, resample)?,
            read_u8_band(&band2, path, offset, win, out, resample)?,
            read_u8_band(&band3, path, offset, win, out, resample)?,
        );
        let alpha = if bands >= 4 {
            let band4 = dataset.rasterband(4).map_err(|e| named(path, &e))?;
            if band4.color_interpretation() == ColorInterpretation::AlphaBand {
                Some(read_u8_band(&band4, path, offset, win, out, resample)?)
            } else {
                None
            }
        } else {
            None
        };
        let (nd1, nd2, nd3) = (nodata_u8(&band1), nodata_u8(&band2), nodata_u8(&band3));
        let single_band_nd_mask = if nd1.is_some() && (nd2.is_none() || nd3.is_none()) {
            band1.open_mask_band().ok().and_then(|mb| {
                mb.read_as::<u8>(offset, win, out, Some(ResampleAlg::NearestNeighbour))
                    .ok()
                    .map(|b| b.into_shape_and_vec().1)
            })
        } else {
            None
        };
        for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let (r, g, b) = (red[i], green[i], blue[i]);
            pixel[..3].copy_from_slice(&[r, g, b]);
            let mut a = alpha.as_ref().map_or(255, |band| band[i]);
            if let (Some(n1), Some(n2), Some(n3)) = (nd1, nd2, nd3) {
                if r == n1 && g == n2 && b == n3 {
                    a = 0;
                }
            } else if single_band_nd_mask.as_ref().is_some_and(|m| m[i] == 0) {
                a = 0;
            }
            if explicit_mask.as_ref().is_some_and(|m| m[i] == 0) {
                a = 0;
            }
            pixel[3] = a;
        }
    } else {
        let grey = read_u8_band(&band1, path, offset, win, out, resample)?;
        let alpha = if bands == 2 {
            let band2 = dataset.rasterband(2).map_err(|e| named(path, &e))?;
            if band2.color_interpretation() == ColorInterpretation::AlphaBand {
                Some(read_u8_band(&band2, path, offset, win, out, resample)?)
            } else {
                None
            }
        } else {
            None
        };
        let nd1 = nodata_u8(&band1);
        let table = color_table.map(|colours| {
            (0..256)
                .map(|i| {
                    colours.entry_as_rgb(i).map_or([0, 0, 0, 255], |c| {
                        [c.r, c.g, c.b, c.a].map(|v| u8::try_from(v.clamp(0, 255)).unwrap_or(255))
                    })
                })
                .collect::<Vec<[u8; 4]>>()
        });
        for (i, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let value = grey[i];
            let colour = table.as_ref().map_or([value, value, value, 255], |t| t[usize::from(value)]);
            pixel.copy_from_slice(&colour);
            if let Some(band) = &alpha {
                pixel[3] = band[i];
            }
            if nd1 == Some(value) || explicit_mask.as_ref().is_some_and(|m| m[i] == 0) {
                pixel[3] = 0;
            }
        }
    }
    Ok(rgba)
}
