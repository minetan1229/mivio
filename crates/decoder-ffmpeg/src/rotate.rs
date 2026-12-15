pub fn rotate_rgba_upright(
    src: &[u8],
    width: u32,
    height: u32,
    rotation_degrees: i32,
) -> (u32, u32, Vec<u8>) {
    let w = width as usize;
    let h = height as usize;
    let deg = rotation_degrees.rem_euclid(360);
    if deg == 0
        || w == 0
        || h == 0
        || w.checked_mul(h).and_then(|n| n.checked_mul(4)) != Some(src.len())
    {
        return (width, height, src.to_vec());
    }

    match deg {
        90 => {
            let mut dst = vec![0u8; src.len()];
            let new_w = h;
            for y in 0..h {
                for x in 0..w {
                    let src_off = (y * w + x) * 4;
                    let dst_x = h - 1 - y;
                    let dst_y = x;
                    let dst_off = (dst_y * new_w + dst_x) * 4;
                    dst[dst_off..dst_off + 4].copy_from_slice(&src[src_off..src_off + 4]);
                }
            }
            (height, width, dst)
        }
        180 => {
            let mut dst = vec![0u8; src.len()];
            for y in 0..h {
                for x in 0..w {
                    let src_off = (y * w + x) * 4;
                    let dst_x = w - 1 - x;
                    let dst_y = h - 1 - y;
                    let dst_off = (dst_y * w + dst_x) * 4;
                    dst[dst_off..dst_off + 4].copy_from_slice(&src[src_off..src_off + 4]);
                }
            }
            (width, height, dst)
        }
        270 => {
            let mut dst = vec![0u8; src.len()];
            let new_w = h;
            for y in 0..h {
                for x in 0..w {
                    let src_off = (y * w + x) * 4;
                    let dst_x = y;
                    let dst_y = w - 1 - x;
                    let dst_off = (dst_y * new_w + dst_x) * 4;
                    dst[dst_off..dst_off + 4].copy_from_slice(&src[src_off..src_off + 4]);
                }
            }
            (height, width, dst)
        }
        _ => (width, height, src.to_vec()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotates_2x1_rgba_across_90_180_270_degrees() {
        let src = vec![1, 2, 3, 255, 4, 5, 6, 255];
        let (w90, h90, r90) = rotate_rgba_upright(&src, 2, 1, 90);
        assert_eq!((w90, h90), (1, 2));
        assert_eq!(r90, vec![1, 2, 3, 255, 4, 5, 6, 255]);

        let (w180, h180, r180) = rotate_rgba_upright(&src, 2, 1, 180);
        assert_eq!((w180, h180), (2, 1));
        assert_eq!(r180, vec![4, 5, 6, 255, 1, 2, 3, 255]);

        let (w270, h270, r270) = rotate_rgba_upright(&src, 2, 1, 270);
        assert_eq!((w270, h270), (1, 2));
        assert_eq!(r270, vec![4, 5, 6, 255, 1, 2, 3, 255]);
    }
}
