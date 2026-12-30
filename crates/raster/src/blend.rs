//! Mixes colours into a row of pixels, two pixels at a time where the processor can.
//!
//! Colours are blue, green, red, alpha, already multiplied by alpha. The moving ones are whole
//! numbers with 16 bits after the point.
#![allow(unsafe_code)]

/// Spreads the rounding of a gradient over a pattern, or its steps would show in the dark.
pub fn pattern(x: usize, y: usize) -> [i32; 4] {
    const BAYER: [[i32; 4]; 4] = [[0, 8, 2, 10], [12, 4, 14, 6], [3, 11, 1, 9], [15, 7, 13, 5]];
    let row = &BAYER[y % 4];
    std::array::from_fn(|i| row[(x + i) % 4] * 4096 + 2048)
}

/// Draws a colour that starts at `color` and changes by `step` with each pixel.
pub fn gradient(pixels: &mut [[u8; 4]], color: [i32; 4], step: [i32; 4], pattern: [i32; 4]) {
    if step == [0; 4] && color[3] >> 16 == 255 {
        pixels.fill(color.map(|c| (c >> 16).clamp(0, 255) as u8));
        return;
    }
    #[cfg(target_arch = "x86_64")]
    // SAFETY: every 64-bit processor of this kind has SSE2. `chunk` is two pixels, eight bytes.
    unsafe {
        use std::arch::x86_64::*;
        let vector = |v: [i32; 4]| _mm_loadu_si128(v.as_ptr().cast());
        let mut one = vector(color);
        let step_one = vector(step);
        let mut two = _mm_add_epi32(one, step_one);
        let step_two = _mm_add_epi32(step_one, step_one);
        let mut noise = [[pattern[0], pattern[1]], [pattern[2], pattern[3]]].map(|p| p.map(|v| _mm_set1_epi32(v)));
        let (pairs, last) = pixels.as_chunks_mut::<2>();
        for chunk in pairs {
            let c = _mm_packs_epi32(_mm_srai_epi32(_mm_add_epi32(one, noise[0][0]), 16), _mm_srai_epi32(_mm_add_epi32(two, noise[0][1]), 16));
            over(chunk, _mm_max_epi16(c, _mm_setzero_si128()));
            one = _mm_add_epi32(one, step_two);
            two = _mm_add_epi32(two, step_two);
            noise.swap(0, 1);
        }
        if let [p] = last {
            let mut pair = [*p; 2];
            let c = _mm_srai_epi32(_mm_add_epi32(one, noise[0][0]), 16);
            over(&mut pair, _mm_max_epi16(_mm_packs_epi32(c, c), _mm_setzero_si128()));
            *p = pair[0];
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let mut color = color;
        for (i, p) in pixels.iter_mut().enumerate() {
            let c: [u8; 4] = std::array::from_fn(|k| ((color[k] + pattern[i % 4]) >> 16).clamp(0, 255) as u8);
            *p = over_one(*p, c);
            color = std::array::from_fn(|k| color[k] + step[k]);
        }
    }
}

/// Draws `texels`, tinted with a colour that can change like in `gradient`.
pub fn tinted(pixels: &mut [[u8; 4]], texels: &[[u8; 4]], color: [i32; 4], step: [i32; 4]) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: as above.
    unsafe {
        use std::arch::x86_64::*;
        let vector = |v: [i32; 4]| _mm_loadu_si128(v.as_ptr().cast());
        let half = _mm_set1_epi32(1 << 15);
        let mut one = _mm_add_epi32(vector(color), half);
        let step_one = vector(step);
        let mut two = _mm_add_epi32(one, step_one);
        let step_two = _mm_add_epi32(step_one, step_one);
        let zero = _mm_setzero_si128();
        let most = _mm_set1_epi16(255);
        let (pairs, last) = pixels.as_chunks_mut::<2>();
        let (from, from_last) = texels.as_chunks::<2>();
        for (chunk, t) in pairs.iter_mut().zip(from) {
            let c = _mm_min_epi16(_mm_max_epi16(_mm_packs_epi32(_mm_srai_epi32(one, 16), _mm_srai_epi32(two, 16)), zero), most);
            over(chunk, by(_mm_unpacklo_epi8(_mm_loadl_epi64(t.as_ptr().cast()), zero), c));
            one = _mm_add_epi32(one, step_two);
            two = _mm_add_epi32(two, step_two);
        }
        if let ([p], [t]) = (last, from_last) {
            let mut pair = [*p; 2];
            let c = _mm_srai_epi32(one, 16);
            let c = _mm_min_epi16(_mm_max_epi16(_mm_packs_epi32(c, c), zero), most);
            over(&mut pair, by(_mm_unpacklo_epi8(_mm_loadl_epi64([*t; 2].as_ptr().cast()), zero), c));
            *p = pair[0];
        }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        let mut color = color.map(|c| c + (1 << 15));
        for (p, t) in pixels.iter_mut().zip(texels) {
            let c = std::array::from_fn(|k| by_one(t[k] as u16, (color[k] >> 16).clamp(0, 255) as u16));
            *p = over_one(*p, c);
            color = std::array::from_fn(|k| color[k] + step[k]);
        }
    }
}

/// `a * b / 255`, rounded, for numbers up to 255.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn by(a: std::arch::x86_64::__m128i, b: std::arch::x86_64::__m128i) -> std::arch::x86_64::__m128i {
    use std::arch::x86_64::*;
    unsafe {
        let x = _mm_add_epi16(_mm_mullo_epi16(a, b), _mm_set1_epi16(128));
        _mm_srli_epi16(_mm_add_epi16(x, _mm_srli_epi16(x, 8)), 8)
    }
}

/// Puts two colours, as eight 16-bit numbers from 0 to 255, over two pixels.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
unsafe fn over(pixels: &mut [[u8; 4]; 2], color: std::arch::x86_64::__m128i) {
    use std::arch::x86_64::*;
    unsafe {
        let most = _mm_set1_epi16(255);
        let color = _mm_min_epi16(color, most);
        let alpha = _mm_shufflehi_epi16(_mm_shufflelo_epi16(color, 0xff), 0xff);
        let under = _mm_unpacklo_epi8(_mm_loadl_epi64(pixels.as_ptr().cast()), _mm_setzero_si128());
        let mixed = _mm_add_epi16(color, by(under, _mm_sub_epi16(most, alpha)));
        _mm_storel_epi64(pixels.as_mut_ptr().cast(), _mm_packus_epi16(mixed, mixed));
    }
}

#[cfg(any(test, not(target_arch = "x86_64")))]
fn by_one(a: u16, b: u16) -> u8 {
    let x = a * b + 128;
    ((x + (x >> 8)) >> 8) as u8
}

#[cfg(any(test, not(target_arch = "x86_64")))]
fn over_one(under: [u8; 4], c: [u8; 4]) -> [u8; 4] {
    std::array::from_fn(|k| c[k].saturating_add(by_one(under[k] as u16, 255 - c[3] as u16)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_the_plain_sums() {
        let ground: Vec<[u8; 4]> = (0..77u32).map(|i| [(i * 3) as u8, (i * 7) as u8, (i * 13) as u8, 255]).collect();
        for n in [1, 2, 3, 8, 77] {
            let color = [40 << 16, 90 << 16, 120 << 16, 130 << 16];
            for step in [[0; 4], [70_000, 40_000, 20_000, 60_000], [-90_000, -90_000, -90_000, -80_000]] {
                let pattern = pattern(n, 3);
                let mut p = ground[..n].to_vec();
                gradient(&mut p, color, step, pattern);
                let mut q = ground[..n].to_vec();
                let texels: Vec<[u8; 4]> = (0..n).map(|i| [(i * 2) as u8, 200, 90, 220]).collect();
                tinted(&mut q, &texels, color, step);
                for i in 0..n {
                    let c = |k: usize, more: i32| ((color[k] + step[k] * i as i32 + more) >> 16).clamp(0, 255);
                    assert_eq!(p[i], over_one(ground[i], std::array::from_fn(|k| c(k, pattern[i % 4]) as u8)), "{n} {i} {step:?}");
                    let t = std::array::from_fn(|k| by_one(texels[i][k] as u16, c(k, 1 << 15) as u16));
                    assert_eq!(q[i], over_one(ground[i], t), "{n} {i} {step:?}");
                }
            }
        }
    }
}
