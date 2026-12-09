//! Commit authors' pictures: their GitHub or Gravatar URL, the URLs that had none, and the identicon standing in.

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};

/// A URL that answered 404 isn't asked again for this long, across restarts.
const MISSING_AVATAR_TTL: Duration = Duration::from_secs(24 * 60 * 60);
const AVATAR_PIXELS: u32 = 96;
const IDENTICON_SATURATION: f32 = 0.7;
const IDENTICON_LIGHTNESS: f32 = 0.5;

/// A GitHub noreply email's GitHub avatar, else the email's Gravatar (404 when it has none).
pub fn avatar_url(email: &str) -> String {
    let email = email.trim().to_lowercase();
    if let Some(local_part) = email.strip_suffix("@users.noreply.github.com") {
        return match local_part.split_once('+') {
            Some((user_id, _)) if user_id.chars().all(|char| char.is_ascii_digit()) => {
                format!("https://avatars.githubusercontent.com/u/{user_id}?s={AVATAR_PIXELS}&v=4")
            }
            _ => format!("https://avatars.githubusercontent.com/{local_part}?s={AVATAR_PIXELS}"),
        };
    }
    format!(
        "https://www.gravatar.com/avatar/{}?d=404&s={AVATAR_PIXELS}",
        md5_hex(&email)
    )
}

fn md5_hex(text: &str) -> String {
    Md5::digest(text.as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// The picture's bytes, `None` when the URL has none (404); errors when offline.
pub fn fetch_avatar(url: &str) -> Result<Option<Vec<u8>>, ureq::Error> {
    match ureq::get(url).header("User-Agent", "gitgud").call() {
        Ok(mut response) => Ok(Some(response.body_mut().read_to_vec()?)),
        Err(ureq::Error::StatusCode(404)) => Ok(None),
        Err(error) => Err(error),
    }
}

/// The URLs that answered 404, and when.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MissingAvatars {
    since: HashMap<String, SystemTime>,
}

impl MissingAvatars {
    pub fn is_missing(&self, url: &str, now: SystemTime) -> bool {
        self.since
            .get(url)
            .is_some_and(|missing_since| is_recent(*missing_since, now))
    }

    /// Remembers `url`, forgetting the ones whose time is up.
    pub fn remember(&mut self, url: &str, now: SystemTime) {
        self.since
            .retain(|_, missing_since| is_recent(*missing_since, now));
        self.since.insert(url.to_string(), now);
    }
}

fn is_recent(missing_since: SystemTime, now: SystemTime) -> bool {
    now.duration_since(missing_since)
        .is_ok_and(|elapsed| elapsed < MISSING_AVATAR_TTL)
}

/// A 5×5 symmetric pattern in one color, as identicon.js draws it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Identicon {
    pub rgb: [u8; 3],
    /// `cells[row][column]`: true where the color is.
    pub cells: [[bool; 5]; 5],
}

pub fn identicon(email: &str) -> Identicon {
    identicon_of_hash(&md5_hex(email))
}

/// The middle column from the hash's first 5 digits, then the columns beside it and the outer ones, mirrored.
pub fn identicon_of_hash(hash_hex: &str) -> Identicon {
    let digit = |index: usize| {
        hash_hex
            .get(index..index + 1)
            .and_then(|digit| u8::from_str_radix(digit, 16).ok())
            .unwrap_or(0)
    };
    let mut cells = [[false; 5]; 5];
    for index in 0..15 {
        let is_filled = digit(index) % 2 == 0;
        let row = index % 5;
        let columns: &[usize] = match index / 5 {
            0 => &[2],
            1 => &[1, 3],
            _ => &[0, 4],
        };
        for column in columns {
            cells[row][*column] = is_filled;
        }
    }
    let hue_digits = hash_hex
        .get(hash_hex.len().saturating_sub(7)..)
        .unwrap_or("0");
    let hue = u32::from_str_radix(hue_digits, 16).unwrap_or(0) as f32 / 0x0fff_ffff as f32;
    Identicon {
        rgb: hsl_to_rgb(hue, IDENTICON_SATURATION, IDENTICON_LIGHTNESS),
        cells,
    }
}

/// `hue`, `saturation` and `lightness` from 0 to 1.
fn hsl_to_rgb(hue: f32, saturation: f32, lightness: f32) -> [u8; 3] {
    let chroma = (1.0 - (2.0 * lightness - 1.0).abs()) * saturation;
    let sector = (hue * 6.0).rem_euclid(6.0);
    let second = chroma * (1.0 - (sector % 2.0 - 1.0).abs());
    let (red, green, blue) = match sector as u32 {
        0 => (chroma, second, 0.0),
        1 => (second, chroma, 0.0),
        2 => (0.0, chroma, second),
        3 => (0.0, second, chroma),
        4 => (second, 0.0, chroma),
        _ => (chroma, 0.0, second),
    };
    let lowest = lightness - chroma / 2.0;
    [red, green, blue].map(|channel| ((channel + lowest) * 255.0).round() as u8)
}

#[cfg(test)]
mod tests;
