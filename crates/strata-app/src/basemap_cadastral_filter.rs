//! Strips the semi-transparent cream parcel fill (`RGBA(255, 244, 212, 118)`) from VWorld
//! `lp_pa_cbnd_bonbun,lp_pa_cbnd_bubun` WMS PNG tiles using Porter-Duff `source-over` unmixing,
//! leaving parcel outlines, lot numbers, and white text halos crisp over satellite/base maps.

/// Measured VWorld WMS `lp_pa_cbnd_bonbun,lp_pa_cbnd_bubun` uniform parcel polygon fill.
const FILL_RGB: [f32; 3] = [255.0, 244.0, 212.0];
const FILL_ALPHA_BYTE: u8 = 118;
const FILL_ALPHA: f32 = FILL_ALPHA_BYTE as f32 / 255.0;
const FILL_NOISE_MAX_ALPHA: u8 = 122;
const UNMIX_SLACK_PREMUL: f32 = 6.0;

/// Removes the uniform VWorld cadastral parcel fill while preserving outlines and labels.
/// Uses exact Porter-Duff `source-over` unmixing on straight (unmultiplied) RGBA8 bytes off
/// the UI thread (`O(pixels)`).
pub(crate) fn strip_cadastral_parcel_fill(rgba: &mut [u8]) {
    for px in rgba.chunks_exact_mut(4) {
        let a = px[3];
        if a == 0 || a == 255 {
            continue;
        }
        if a <= FILL_NOISE_MAX_ALPHA {
            if px[0] >= 240 && px[1] >= 225 && px[2] >= 190 {
                px.copy_from_slice(&[0, 0, 0, 0]);
            }
            continue;
        }
        let alpha_out = f32::from(a) / 255.0;
        let alpha_f = (alpha_out - FILL_ALPHA) / (1.0 - FILL_ALPHA);
        if alpha_f <= 0.0 {
            px.copy_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        let w_b = FILL_ALPHA * (1.0 - alpha_f);
        let premul_out = [
            f32::from(px[0]) * alpha_out,
            f32::from(px[1]) * alpha_out,
            f32::from(px[2]) * alpha_out,
        ];
        // Pixels sitting directly over empty transparent sea fail this check and stay untouched.
        let valid_over_fill = (0..3).all(|i| premul_out[i] >= FILL_RGB[i] * w_b - UNMIX_SLACK_PREMUL);
        if !valid_over_fill {
            continue;
        }
        let a_f = (alpha_f * 255.0).round().clamp(0.0, 255.0) as u8;
        if a_f == 0 {
            px.copy_from_slice(&[0, 0, 0, 0]);
            continue;
        }
        px[0] = ((premul_out[0] - FILL_RGB[0] * w_b) / alpha_f).round().clamp(0.0, 255.0) as u8;
        px[1] = ((premul_out[1] - FILL_RGB[1] * w_b) / alpha_f).round().clamp(0.0, 255.0) as u8;
        px[2] = ((premul_out[2] - FILL_RGB[2] * w_b) / alpha_f).round().clamp(0.0, 255.0) as u8;
        px[3] = a_f;
    }
}

#[cfg(test)]
mod tests {
    use super::strip_cadastral_parcel_fill;

    fn run(px: [u8; 4]) -> [u8; 4] {
        let mut buf = px;
        strip_cadastral_parcel_fill(&mut buf);
        buf
    }

    #[test]
    fn strips_exact_cream_fill_sea_fringe_and_near_fill_noise() {
        assert_eq!(run([255, 244, 212, 118]), [0, 0, 0, 0]);
        assert_eq!(run([255, 244, 212, 60]), [0, 0, 0, 0]);
        assert_eq!(run([255, 242, 208, 120]), [0, 0, 0, 0]);
    }

    #[test]
    fn preserves_opaque_outlines_labels_and_halos_verbatim() {
        for px in [
            [255, 170, 0, 255],
            [128, 64, 0, 255],
            [71, 143, 252, 255],
            [255, 255, 255, 255],
            [0, 0, 0, 0],
        ] {
            assert_eq!(run(px), px);
        }
    }

    #[test]
    fn unmixes_antialiased_halo_and_orange_lines_over_cream_fill() {
        let halo = run([255, 254, 249, 220]);
        assert!(halo[0] >= 253 && halo[1] >= 253 && halo[2] >= 253, "halo rgb={halo:?}");
        assert!((185..=195).contains(&halo[3]), "halo alpha={}", halo[3]);

        let orange = run([253, 232, 186, 133]);
        assert!(orange[0] > 220 && orange[1] > 150 && orange[2] < 110, "orange rgb={orange:?}");
        assert!((22..=34).contains(&orange[3]), "orange alpha={}", orange[3]);
    }

    #[test]
    fn preserves_antialiased_orange_directly_over_transparent_sea() {
        let sea_aa = [255, 170, 0, 180];
        assert_eq!(run(sea_aa), sea_aa);
    }
}
