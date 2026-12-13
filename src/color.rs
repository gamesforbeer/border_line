// --------------------------------------------------------------------------------------------------------------------
// Colours as they appear in the document: sRGB, written as "#rrggbb" or "#rrggbbaa" hex strings.

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// An sRGB colour with straight (unpremultiplied) alpha.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rgba(pub [u8; 4]);

impl Rgba {
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self([r, g, b, 255])
    }

    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self([r, g, b, a])
    }

    /// Linear RGB with straight alpha, for lighting maths.
    pub fn to_linear(self) -> [f32; 4] {
        let [r, g, b, a] = self.0;
        [srgb_to_linear(r), srgb_to_linear(g), srgb_to_linear(b), a as f32 / 255.0]
    }

    pub fn to_hex(self) -> String {
        let [r, g, b, a] = self.0;
        if a == 255 {
            format!("#{r:02x}{g:02x}{b:02x}")
        } else {
            format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
        }
    }

    /// Parses "#rgb", "#rrggbb" or "#rrggbbaa".
    pub fn from_hex(text: &str) -> Result<Self, String> {
        let digits = text.trim().strip_prefix('#').ok_or_else(|| format!("colour '{text}' must start with #"))?;
        let nibble = |c: char| c.to_digit(16).map(|d| d as u8).ok_or_else(|| format!("bad hex digit in '{text}'"));
        let chars: Vec<char> = digits.chars().collect();
        match chars.len() {
            3 => {
                let mut out = [255u8; 4];
                for (i, c) in chars.iter().enumerate() {
                    let n = nibble(*c)?;
                    out[i] = n * 16 + n;
                }
                Ok(Self(out))
            }
            6 | 8 => {
                let mut out = [255u8; 4];
                for i in 0..chars.len() / 2 {
                    out[i] = nibble(chars[i * 2])? * 16 + nibble(chars[i * 2 + 1])?;
                }
                Ok(Self(out))
            }
            _ => Err(format!("colour '{text}' must be #rgb, #rrggbb or #rrggbbaa")),
        }
    }
}

pub fn srgb_to_linear(c: u8) -> f32 {
    let c = c as f32 / 255.0;
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

impl Serialize for Rgba {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgba {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let text = String::deserialize(d)?;
        Rgba::from_hex(&text).map_err(serde::de::Error::custom)
    }
}

// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// --------------------------------------------------------------------------------------------------------------------
// Tests

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_round_trips() {
        for text in ["#e8b04a", "#10203040"] {
            assert_eq!(Rgba::from_hex(text).unwrap().to_hex(), text);
        }
        assert_eq!(Rgba::from_hex("#fa0").unwrap(), Rgba::rgb(255, 170, 0));
    }

    #[test]
    fn bad_hex_is_an_error() {
        assert!(Rgba::from_hex("e8b04a").is_err());
        assert!(Rgba::from_hex("#e8b04").is_err());
        assert!(Rgba::from_hex("#zzzzzz").is_err());
    }

    #[test]
    fn linear_conversion_hits_the_ends() {
        assert_eq!(srgb_to_linear(0), 0.0);
        assert!((srgb_to_linear(255) - 1.0).abs() < 1e-6);
    }
}
