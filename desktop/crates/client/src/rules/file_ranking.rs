use std::collections::{HashMap, HashSet};

use serde::Serialize;

use super::collation::locale_compare;
use minicode_display::mentions::ProjectFile;
use minicode_kernel::{js_space, js_trim};

pub const MAX_RECENTS: usize = 30;
pub const MAX_RESULTS: usize = 80;
const NAME_BONUS: i64 = 400;
const RECENCY_WEIGHT: i64 = 8;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct FuzzyHit {
    pub score: i64,
    pub positions: Vec<usize>,
}

fn lower_units(text: &str) -> Vec<u16> {
    text.to_lowercase().encode_utf16().collect()
}

fn is_break(unit: u16) -> bool {
    matches!(
        char::from_u32(u32::from(unit)),
        Some('/' | '\\' | '-' | '_' | '.' | ' ')
    )
}

fn is_upper(unit: u16) -> bool {
    (u16::from(b'A')..=u16::from(b'Z')).contains(&unit)
}

fn match_token(query: &str, text: &str) -> Option<FuzzyHit> {
    if query.is_empty() {
        return Some(FuzzyHit {
            score: 0,
            positions: Vec::new(),
        });
    }
    let needle = lower_units(query);
    let hay = lower_units(text);
    let original: Vec<u16> = text.encode_utf16().collect();
    let mut positions = Vec::new();
    let mut score: i64 = 0;
    let mut consecutive: i64 = 0;
    let mut qi = 0;
    for (index, unit) in hay.iter().enumerate() {
        if qi >= needle.len() {
            break;
        }
        if *unit != needle[qi] {
            consecutive = 0;
            continue;
        }
        positions.push(index);
        consecutive += 1;
        score += 1 + consecutive * 4;
        let at = |i: usize| original.get(i).copied().unwrap_or(0);
        if index == 0 || is_break(at(index - 1)) {
            score += 14;
        } else if is_upper(at(index)) && !is_upper(at(index - 1)) {
            score += 10;
        }
        qi += 1;
    }
    if qi != needle.len() {
        return None;
    }
    score -=
        i64::try_from(hay.len()).unwrap_or(i64::MAX) - i64::try_from(needle.len()).unwrap_or(0);
    Some(FuzzyHit { score, positions })
}

pub fn fuzzy_match(query: &str, text: &str) -> Option<FuzzyHit> {
    let tokens: Vec<&str> = query
        .split(js_space)
        .filter(|token| !token.is_empty())
        .collect();
    match tokens.as_slice() {
        [] => Some(FuzzyHit {
            score: 0,
            positions: Vec::new(),
        }),
        [token] => match_token(token, text),
        tokens => {
            let mut score = 0;
            let mut positions = Vec::new();
            for token in tokens {
                let hit = match_token(token, text)?;
                score += hit.score;
                positions.extend(hit.positions);
            }
            positions.sort_unstable();
            Some(FuzzyHit { score, positions })
        }
    }
}

pub fn score_path(query: &str, relative: &str, name: &str) -> Option<FuzzyHit> {
    let needle = js_trim(query);
    if needle.is_empty() {
        return Some(FuzzyHit {
            score: 0,
            positions: Vec::new(),
        });
    }
    let offset = relative
        .encode_utf16()
        .count()
        .saturating_sub(name.encode_utf16().count());
    if let Some(hit) = fuzzy_match(needle, name) {
        return Some(FuzzyHit {
            score: hit.score + NAME_BONUS,
            positions: hit
                .positions
                .into_iter()
                .map(|index| index + offset)
                .collect(),
        });
    }
    fuzzy_match(needle, relative)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RankedFile {
    pub file: ProjectFile,
    pub score: i64,
    pub positions: Vec<usize>,
}

pub fn rank_project_files(
    files: &[ProjectFile],
    query: &str,
    recents: &[String],
    limit: usize,
) -> Vec<RankedFile> {
    if js_trim(query).is_empty() {
        let by_path: HashMap<&str, &ProjectFile> = files
            .iter()
            .map(|file| (file.path.as_str(), file))
            .collect();
        let mut seen = HashSet::new();
        let mut out = Vec::new();
        for path in recents {
            if !seen.insert(path.as_str()) {
                continue;
            }
            let Some(file) = by_path.get(path.as_str()) else {
                continue;
            };
            out.push(RankedFile {
                file: (*file).clone(),
                score: 0,
                positions: Vec::new(),
            });
            if out.len() >= limit {
                break;
            }
        }
        return out;
    }
    let mut recent_rank: HashMap<&str, usize> = HashMap::new();
    for (index, path) in recents.iter().enumerate() {
        recent_rank.insert(path.as_str(), index);
    }
    let mut scored: Vec<RankedFile> = files
        .iter()
        .filter_map(|file| {
            let hit = score_path(query, &file.relative, &file.name)?;
            let recency = recent_rank.get(file.path.as_str()).map_or(0, |rank| {
                (i64::try_from(MAX_RECENTS).unwrap_or(0) - i64::try_from(*rank).unwrap_or(0))
                    * RECENCY_WEIGHT
            });
            Some(RankedFile {
                file: file.clone(),
                score: hit.score + recency,
                positions: hit.positions,
            })
        })
        .collect();
    scored.sort_by(|a, b| {
        b.score
            .cmp(&a.score)
            .then_with(|| {
                a.file
                    .relative
                    .encode_utf16()
                    .count()
                    .cmp(&b.file.relative.encode_utf16().count())
            })
            .then_with(|| locale_compare(&a.file.relative, &b.file.relative))
    });
    scored.truncate(limit);
    scored
}
