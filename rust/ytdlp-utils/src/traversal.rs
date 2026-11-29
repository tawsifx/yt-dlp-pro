//! Safe nested object traversal matching `yt_dlp/utils/traversal.py` (`traverse_obj`).

use serde_json::{Map, Value};

/// Expected value type filter for [`traverse_obj`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpectedType {
    String,
    Number,
    Integer,
    Bool,
    Object,
    Array,
}

impl ExpectedType {
    /// Returns `Some(val.clone())` if `val` matches this type, else `None`.
    pub fn check(self, val: &Value) -> Option<Value> {
        let matches = match self {
            Self::String => val.is_string(),
            Self::Number => val.is_number(),
            Self::Integer => val.is_i64() || val.is_u64(),
            Self::Bool => val.is_boolean(),
            Self::Object => val.is_object(),
            Self::Array => val.is_array(),
        };
        if matches { Some(val.clone()) } else { None }
    }
}

/// A single step in a [`TraversalPath`].
#[derive(Clone)]
pub enum TraversalKey {
    /// `None` in Python: return the current object unchanged.
    Identity,
    /// String key into a JSON object.
    Key(String),
    /// Integer index into a JSON array (or string when `traverse_string = true`).
    /// Negative indices count from the end.
    Index(isize),
    /// Slice `(start, stop, step)` into a JSON array (or string when `traverse_string = true`).
    Slice(Option<isize>, Option<isize>, Option<isize>),
    /// `...` (`Ellipsis`) in Python: branch over all values in an object or array.
    All,
    /// `tuple`/`list` in Python: branch out and collect results from each sub-path.
    Branches(Vec<TraversalPath>),
    /// `dict` in Python: transform the current object into a new JSON object.
    Dict(Vec<(String, TraversalPath)>),
    /// `any` builtin in Python: take the first non-unhelpful value, resetting branching.
    Any,
    /// `all` builtin in Python: collect all non-unhelpful values into an array, resetting branching.
    AllItems,
    /// `filter` builtin in Python: keep only truthy values.
    Filter,
    /// `{type}` in Python: keep only values matching the expected type.
    Type(ExpectedType),
    /// `{func}` in Python: transform the current value.
    Transform(fn(&Value) -> Option<Value>),
    /// `function(key, val)` in Python: branch and keep values where predicate returns `true`.
    Predicate(fn(Option<&str>, &Value) -> bool),
}

/// A sequence of [`TraversalKey`] steps.
pub type TraversalPath = Vec<TraversalKey>;

/// Options controlling [`traverse_obj`] behavior.
#[derive(Debug, Clone)]
pub struct TraverseOptions {
    pub default: Option<Value>,
    pub expected_type: Option<ExpectedType>,
    pub get_all: bool,
    pub casesense: bool,
    pub traverse_string: bool,
}

impl Default for TraverseOptions {
    fn default() -> Self {
        Self {
            default: None,
            expected_type: None,
            get_all: true,
            casesense: true,
            traverse_string: false,
        }
    }
}

/// Convenience constructors for building [`TraversalPath`]s.
pub fn key(k: impl Into<String>) -> TraversalKey {
    TraversalKey::Key(k.into())
}

pub fn idx(i: isize) -> TraversalKey {
    TraversalKey::Index(i)
}

pub fn slice(start: Option<isize>, stop: Option<isize>, step: Option<isize>) -> TraversalKey {
    TraversalKey::Slice(start, stop, step)
}

pub fn all() -> TraversalKey {
    TraversalKey::All
}

pub fn branches(paths: Vec<TraversalPath>) -> TraversalKey {
    TraversalKey::Branches(paths)
}

pub fn dict(entries: Vec<(impl Into<String>, TraversalPath)>) -> TraversalKey {
    TraversalKey::Dict(entries.into_iter().map(|(k, p)| (k.into(), p)).collect())
}

/// Returns `true` if `val` is unhelpful (`null` or empty `{}`), matching Python's `item not in (None, {})`.
fn is_unhelpful(val: &Value) -> bool {
    match val {
        Value::Null => true,
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

/// Python truthiness for `serde_json::Value` (used by `TraversalKey::Filter`).
fn is_truthy(val: &Value) -> bool {
    match val {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0),
        Value::String(s) => !s.is_empty(),
        Value::Array(a) => !a.is_empty(),
        Value::Object(m) => !m.is_empty(),
    }
}

fn resolve_index(len: usize, index: isize) -> Option<usize> {
    if index >= 0 {
        let u = index as usize;
        if u < len { Some(u) } else { None }
    } else {
        let abs = index.unsigned_abs();
        len.checked_sub(abs)
    }
}

fn apply_slice_indices(
    len: usize,
    start: Option<isize>,
    stop: Option<isize>,
    step: Option<isize>,
) -> Vec<usize> {
    let step = step.unwrap_or(1);
    if step == 0 || len == 0 {
        return Vec::new();
    }
    let len_i = len as isize;
    let mut indices = Vec::new();
    if step > 0 {
        let mut s = start.map_or(0, |v| {
            if v < 0 {
                (len_i + v).max(0)
            } else {
                v.min(len_i)
            }
        });
        let e = stop.map_or(len_i, |v| {
            if v < 0 {
                (len_i + v).max(0)
            } else {
                v.min(len_i)
            }
        });
        while s < e {
            indices.push(s as usize);
            s += step;
        }
    } else {
        let mut s = start.map_or(len_i - 1, |v| {
            if v < 0 {
                (len_i + v).max(-1)
            } else {
                v.min(len_i - 1)
            }
        });
        let e = stop.map_or(-1, |v| {
            if v < 0 {
                (len_i + v).max(-1)
            } else {
                v.min(len_i - 1)
            }
        });
        while s > e {
            if s >= 0 && s < len_i {
                indices.push(s as usize);
            }
            s += step;
        }
    }
    indices
}

fn to_traverse_string(val: &Value) -> String {
    match val {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(b) => if *b { "True" } else { "False" }.to_string(),
        Value::Null => "None".to_string(),
        other => other.to_string(),
    }
}

fn apply_key(
    key: &TraversalKey,
    obj: &Value,
    is_last: bool,
    opts: &TraverseOptions,
) -> (bool, Vec<Value>) {
    let mut branching = false;
    let mut results = Vec::new();

    if obj.is_null() && opts.traverse_string {
        if matches!(
            key,
            TraversalKey::All | TraversalKey::Predicate(_) | TraversalKey::Slice(_, _, _)
        ) {
            return (true, Vec::new());
        }
        return (false, Vec::new());
    }

    match key {
        TraversalKey::Identity => {
            results.push(obj.clone());
        }
        TraversalKey::Type(et) => {
            if let Some(v) = et.check(obj) {
                results.push(v);
            }
        }
        TraversalKey::Transform(func) => {
            if let Some(v) = func(obj) {
                results.push(v);
            }
        }
        TraversalKey::Branches(subpaths) => {
            branching = true;
            for branch in subpaths {
                let (mut sub_res, _, _) = apply_path(obj, branch, is_last, opts);
                results.append(&mut sub_res);
            }
        }
        TraversalKey::All => {
            branching = true;
            match obj {
                Value::Object(map) => {
                    results.extend(map.values().cloned());
                }
                Value::Array(arr) => {
                    results.extend(arr.iter().cloned());
                }
                other if opts.traverse_string => {
                    branching = false;
                    results.push(Value::String(to_traverse_string(other)));
                }
                _ => {}
            }
        }
        TraversalKey::Predicate(pred) => {
            branching = true;
            match obj {
                Value::Object(map) => {
                    for (k, v) in map {
                        if pred(Some(k.as_str()), v) {
                            results.push(v.clone());
                        }
                    }
                }
                Value::Array(arr) => {
                    for v in arr {
                        if pred(None, v) {
                            results.push(v.clone());
                        }
                    }
                }
                other if opts.traverse_string => {
                    branching = false;
                    let s = to_traverse_string(other);
                    let mut filtered = String::new();
                    for ch in s.chars() {
                        let ch_val = Value::String(ch.to_string());
                        if pred(None, &ch_val) {
                            filtered.push(ch);
                        }
                    }
                    results.push(Value::String(filtered));
                }
                _ => {}
            }
        }
        TraversalKey::Dict(entries) => {
            let mut out = Map::new();
            for (k, subpath) in entries {
                let val = traverse_single_path(obj, subpath, false, is_last, opts);
                match val {
                    Some(v) => {
                        out.insert(k.clone(), v);
                    }
                    None => {
                        if let Some(def) = &opts.default {
                            out.insert(k.clone(), def.clone());
                        }
                    }
                }
            }
            if !out.is_empty() {
                results.push(Value::Object(out));
            }
        }
        TraversalKey::Key(k) => {
            if let Value::Object(map) = obj {
                if opts.casesense {
                    if let Some(v) = map.get(k) {
                        results.push(v.clone());
                    }
                } else if let Some(v) = map.get(k) {
                    results.push(v.clone());
                } else {
                    let k_lower = k.to_lowercase();
                    if let Some((_, v)) = map.iter().find(|(mk, _)| mk.to_lowercase() == k_lower) {
                        results.push(v.clone());
                    }
                }
            }
        }
        TraversalKey::Index(i) => match obj {
            Value::Array(arr) => {
                if let Some(u) = resolve_index(arr.len(), *i) {
                    results.push(arr[u].clone());
                }
            }
            other if opts.traverse_string => {
                let s = to_traverse_string(other);
                let chars: Vec<char> = s.chars().collect();
                if let Some(u) = resolve_index(chars.len(), *i) {
                    results.push(Value::String(chars[u].to_string()));
                }
            }
            _ => {}
        },
        TraversalKey::Slice(start, stop, step) => match obj {
            Value::Array(arr) => {
                branching = true;
                for idx in apply_slice_indices(arr.len(), *start, *stop, *step) {
                    results.push(arr[idx].clone());
                }
            }
            other if opts.traverse_string => {
                let s = to_traverse_string(other);
                let chars: Vec<char> = s.chars().collect();
                let sliced: String = apply_slice_indices(chars.len(), *start, *stop, *step)
                    .into_iter()
                    .map(|idx| chars[idx])
                    .collect();
                results.push(Value::String(sliced));
            }
            _ => {}
        },
        TraversalKey::Any | TraversalKey::AllItems | TraversalKey::Filter => {
            // Handled at the `apply_path` level over the current `objs` stream.
        }
    }

    (branching, results)
}

fn apply_path(
    start_obj: &Value,
    path: &[TraversalKey],
    test_type: bool,
    opts: &TraverseOptions,
) -> (Vec<Value>, bool, bool) {
    let mut objs = vec![start_obj.clone()];
    let mut has_branched = false;
    let mut last_is_dict = false;
    let mut last_is_branch_container = false;

    for (idx, step) in path.iter().enumerate() {
        let is_last = idx + 1 == path.len();
        last_is_dict = matches!(step, TraversalKey::Dict(_));
        last_is_branch_container =
            matches!(step, TraversalKey::Dict(_) | TraversalKey::Branches(_));

        match step {
            TraversalKey::Any => {
                has_branched = false;
                let first = objs.into_iter().find(|o| !is_unhelpful(o));
                objs = first.into_iter().collect();
                continue;
            }
            TraversalKey::AllItems => {
                has_branched = false;
                let filtered: Vec<Value> = objs.into_iter().filter(|o| !is_unhelpful(o)).collect();
                objs = vec![Value::Array(filtered)];
                continue;
            }
            TraversalKey::Filter => {
                objs.retain(is_truthy);
                continue;
            }
            _ => {}
        }

        let mut next_objs = Vec::new();
        for obj in &objs {
            let (branching, mut res) = apply_key(step, obj, is_last, opts);
            has_branched |= branching;
            next_objs.append(&mut res);
        }
        objs = next_objs;
    }

    if test_type
        && !last_is_branch_container
        && let Some(et) = opts.expected_type
    {
        objs = objs.into_iter().filter_map(|v| et.check(&v)).collect();
    }

    (objs, has_branched, last_is_dict)
}

fn traverse_single_path(
    obj: &Value,
    path: &[TraversalKey],
    allow_empty: bool,
    test_type: bool,
    opts: &TraverseOptions,
) -> Option<Value> {
    let (raw_results, has_branched, is_dict) = apply_path(obj, path, test_type, opts);
    let results: Vec<Value> = raw_results
        .into_iter()
        .filter(|item| !is_unhelpful(item))
        .collect();

    if opts.get_all && has_branched {
        if !results.is_empty() {
            return Some(Value::Array(results));
        }
        if allow_empty {
            return Some(
                opts.default
                    .clone()
                    .unwrap_or_else(|| Value::Array(Vec::new())),
            );
        }
        return None;
    }

    if let Some(first) = results.into_iter().next() {
        Some(first)
    } else if allow_empty && is_dict {
        Some(Value::Object(Map::new()))
    } else {
        None
    }
}

/// Safely traverse nested JSON objects and arrays, matching `yt_dlp.utils.traverse_obj`.
pub fn traverse_obj(obj: &Value, paths: &[TraversalPath], opts: &TraverseOptions) -> Option<Value> {
    for (idx, path) in paths.iter().enumerate() {
        let is_last = idx + 1 == paths.len();
        if let Some(res) = traverse_single_path(obj, path, is_last, true, opts) {
            return Some(res);
        }
    }
    opts.default.clone()
}

/// Convenience helper for traversing a single path with default options.
pub fn traverse_one(obj: &Value, path: &[TraversalKey]) -> Option<Value> {
    traverse_obj(obj, &[path.to_vec()], &TraverseOptions::default())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn basic_keys_indices_and_fallbacks() {
        let data = json!({
            "a": {"b": [10, 20, 30]},
            "fallback": "ok"
        });
        assert_eq!(
            traverse_one(&data, &[key("a"), key("b"), idx(-1)]),
            Some(json!(30))
        );
        assert_eq!(
            traverse_obj(
                &data,
                &[vec![key("missing")], vec![key("fallback")]],
                &TraverseOptions::default(),
            ),
            Some(json!("ok"))
        );
    }

    #[test]
    fn ellipsis_slices_and_branches() {
        let data = json!({
            "formats": [
                {"id": "1", "ext": "mp4"},
                {"id": "2", "ext": "webm"},
                {"id": "3", "ext": "m4a"}
            ]
        });
        assert_eq!(
            traverse_one(&data, &[key("formats"), all(), key("ext")]),
            Some(json!(["mp4", "webm", "m4a"]))
        );
        assert_eq!(
            traverse_one(
                &data,
                &[key("formats"), slice(Some(0), Some(2), None), key("id")]
            ),
            Some(json!(["1", "2"]))
        );
        assert_eq!(
            traverse_one(
                &data,
                &[branches(vec![
                    vec![key("formats"), idx(0), key("id")],
                    vec![key("formats"), idx(2), key("id")],
                ])]
            ),
            Some(json!(["1", "3"]))
        );
    }

    #[test]
    fn type_filters_dict_and_any_all() {
        let data = json!({
            "title": "Video",
            "count": "not_int",
            "items": [null, {}, "first", "second"]
        });
        let opts = TraverseOptions {
            expected_type: Some(ExpectedType::Integer),
            ..Default::default()
        };
        assert_eq!(traverse_obj(&data, &[vec![key("count")]], &opts), None);

        assert_eq!(
            traverse_one(&data, &[key("items"), all(), TraversalKey::Any]),
            Some(json!("first"))
        );
        assert_eq!(
            traverse_one(&data, &[key("items"), all(), TraversalKey::AllItems]),
            Some(json!(["first", "second"]))
        );
        assert_eq!(
            traverse_one(
                &data,
                &[dict(vec![
                    ("t", vec![key("title")]),
                    ("first_item", vec![key("items"), all(), TraversalKey::Any]),
                ])]
            ),
            Some(json!({"t": "Video", "first_item": "first"}))
        );
    }
}
