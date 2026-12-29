//! Recover individual settings without relaxing the validator used for Apply.
use super::*;
use serde_json::{json, Value};

pub(crate) const BASE: &str = include_str!("../../../profiles/Base.json");

// Both inputs arrive on stdin. The helper never opens a user-supplied path.
pub(crate) fn run() -> Result<(), String> {
    let mut input = io::stdin().lock();
    let mut size = [0; 4];
    input.read_exact(&mut size).map_err(|e| e.to_string())?;
    let size = u32::from_le_bytes(size) as usize;
    if size > MAX_PROFILE {
        return Err("Draft too large".into());
    }
    let mut draft = vec![0; size];
    input.read_exact(&mut draft).map_err(|e| e.to_string())?;
    let source = read_profile(input).map_err(|e| e.to_string())?;
    let (result, partial) = merge(
        &String::from_utf8(draft).map_err(|e| e.to_string())?,
        &source,
    )?;
    println!("{}", json!({"profile": result, "partial": partial}));
    Ok(())
}

fn valid(value: &Value) -> bool {
    Profile::parse(&value.to_string()).is_ok()
}

// Try related fields together first (e.g. swapping sticks or shortcuts).
fn apply(result: &mut Value, changes: Vec<(&str, Value)>) {
    if changes.is_empty() {
        return;
    }
    let set = |target: &mut Value, path: &str, value: &Value| {
        let (parent, key) = path.rsplit_once('/').unwrap();
        target.pointer_mut(parent).unwrap()[key] = value.clone();
    };
    let mut next = result.clone();
    for (path, value) in &changes {
        set(&mut next, path, value);
    }
    if valid(&next) {
        *result = next;
    } else if changes.len() > 1 {
        for (path, value) in changes {
            let mut next = result.clone();
            set(&mut next, path, &value);
            if valid(&next) {
                *result = next;
            }
        }
    }
}

pub(crate) fn merge(current: &str, bytes: &[u8]) -> Result<(Value, bool), String> {
    if bytes.len() > MAX_PROFILE {
        return Err("Profile too large".into());
    }
    let text = std::str::from_utf8(bytes)
        .map_err(|e| e.to_string())?
        .trim_start_matches('\u{feff}');
    let mut src: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    if !src.is_object() || src.get("version").is_some_and(|v| v != 1) {
        return Err("Unsupported profile".into());
    }
    let mut out: Value = serde_json::from_str(current).map_err(|e| e.to_string())?;
    if !valid(&out) {
        return Err("Invalid draft".into());
    }
    let original = out.clone();
    let mut copies = out
        .as_object_mut()
        .unwrap()
        .remove("customizations")
        .unwrap_or(json!({}));
    let mut partial = false;
    if let Some(incoming) = src.as_object_mut().unwrap().remove("customizations") {
        if let Value::Object(entries) = incoming {
            let mut probe: Value = serde_json::from_str(BASE).unwrap();
            for (id, copy) in entries {
                probe["customizations"] = json!({(&id): &copy});
                if valid(&probe) {
                    copies[id] = copy;
                } else {
                    partial = true;
                }
            }
        } else {
            partial = true;
        }
    }
    // Complete defaults replace both binding maps, including deliberate omissions.
    if valid(&src) {
        out = src;
    } else {
        partial = true;
        recover_defaults(&mut out, &src)?;
    }
    if copies.as_object().is_some_and(|map| !map.is_empty()) {
        out["customizations"] = copies;
    }
    if partial && out == original {
        return Err("No usable changes".into());
    }
    Profile::parse(&out.to_string())?;
    Ok((out, partial))
}

fn recover_defaults(out: &mut Value, src: &Value) -> Result<(), String> {
    let base: Value = serde_json::from_str(BASE).unwrap();
    let fields = |paths: &[&'static str]| {
        paths
            .iter()
            .filter_map(|&p| src.pointer(p).cloned().map(|v| (p, v)))
            .collect()
    };
    apply(
        out,
        fields(&[
            "/name",
            "/pauseOnFullscreen",
            "/excludeBrowsers",
            "/desktop/enabled",
            "/desktop/vibrateOnToggle",
            "/desktop/toggleHoldMs",
        ]),
    );

    // When both maps belong to a complete document, absent buttons were
    // deliberately unassigned. Free them before validating new shortcuts.
    if src.get("version") == Some(&json!(1))
        && src["desktop"]["toggle"].is_array()
        && src["desktop"]["bindings"].is_object()
        && src["shift"]["bindings"].is_object()
        && src["desktop"]["enabled"].is_boolean()
        && src["shift"]["enabled"].is_boolean()
    {
        for layer in ["desktop", "shift"] {
            out[layer]["bindings"]
                .as_object_mut()
                .unwrap()
                .retain(|id, _| src[layer]["bindings"].get(id).is_some());
        }
    }
    let mut sticks = fields(&["/dedicatedSticks"]);
    let mut tuning = Vec::new();
    for (key, path, max) in [
        ("cursor", "/desktop/cursor", 5000.),
        ("scroll", "/desktop/scroll", 60.),
    ] {
        let Some(input) = src.pointer(path) else {
            continue;
        };
        if input.is_null() {
            sticks.push((path, Value::Null));
            continue;
        }
        if !input.is_object() {
            continue;
        }
        let mut stick = out["desktop"][key].clone();
        if stick.is_null() {
            stick = base["desktop"][key].clone();
        }
        let mut changed = false;
        for field in ["stick", "deadZone", "speed", "acceleration"] {
            if let Some(value) = input.get(field) {
                let mut next = stick.clone();
                next[field] = value.clone();
                if serde_json::from_value::<Stick>(next.clone())
                    .is_ok_and(|s| s.validate(max).is_ok())
                {
                    stick = next;
                    changed = true;
                }
            }
        }
        if changed {
            sticks.push((path, stick.clone()));
            tuning.push((path, stick));
        }
    }
    apply(out, sticks);
    // A conflicting stick assignment must not discard a valid speed or dead zone.
    for (path, mut stick) in tuning {
        if let Some(side) = out.pointer(path).and_then(|v| v.get("stick")) {
            stick["stick"] = side.clone();
            apply(out, vec![(path, stick)]);
        }
    }
    let shortcuts = fields(&["/desktop/toggle", "/shift/modifier", "/shift/enabled"]);
    apply(out, fields(&["/shift/keyboardKey"]));
    apply(out, shortcuts);

    if let Some(s) = src.get("foregroundSuspension").filter(|s| s.is_object()) {
        let mut section = out["foregroundSuspension"].clone();
        if section.is_null() {
            section = base["foregroundSuspension"].clone();
        }
        if let Some(items) = s["executables"].as_array() {
            let good: Vec<_> = items
                .iter()
                .filter_map(Value::as_str)
                .filter(|v| valid_executable(&v.trim().to_lowercase()))
                .collect();
            if items.is_empty() || !good.is_empty() {
                section["executables"] = json!(good);
            }
        }
        if s["enabled"].is_boolean() {
            section["enabled"] = s["enabled"].clone();
        }
        if section["executables"] == json!([]) {
            section["enabled"] = json!(false);
        }
        apply(out, vec![("/foregroundSuspension", section)]);
    }
    let profile = Profile::parse(&out.to_string())?;
    let dedicated = out["dedicatedSticks"] == true;
    let reserved: HashSet<_> = profile
        .shift
        .iter()
        .chain(profile.toggle.iter().filter(|_| profile.toggle.len() == 1))
        .map(|&i| &profile.controls[i])
        .collect();
    for layer in ["desktop", "shift"] {
        let Some(map) = src[layer]["bindings"].as_object() else {
            continue;
        };
        let bindings = out[layer]["bindings"].as_object_mut().unwrap();
        let mut names: HashMap<_, _> = bindings
            .keys()
            .filter_map(|k| parse_control(k, dedicated).ok().map(|c| (c, k.clone())))
            .collect();
        for (key, value) in map {
            let Ok(control) = parse_control(key, dedicated) else {
                continue;
            };
            if reserved.contains(&control) || !value.is_object() {
                continue;
            }
            let Ok(binding) = serde_json::from_value::<Binding>(value.clone()) else {
                continue;
            };
            if binding.action().is_err() {
                continue;
            }
            let id = names.entry(control).or_insert_with(|| key.clone());
            bindings.insert(id.clone(), value.clone());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copies_are_independent_and_import_replaces_only_matching_guids() {
        let a = "00112233445566778899aabbccddeeff";
        let b = "ff112233445566778899aabbccddeeff";
        let mut doc: Value = serde_json::from_str(BASE).unwrap();
        let mut copy = json!({"enabled":true, "desktop":doc["desktop"], "shift":doc["shift"]});
        copy["shift"]["modifier"] = json!("pad:misc1");
        doc["customizations"] = json!({(a):copy,(b):copy});
        let saved = doc.to_string();
        let profile = Profile::parse(&saved).unwrap();
        let selected = profile.resolve(Some(a));
        assert_eq!(
            selected.controls[selected.shift.unwrap()],
            Control::Pad("misc1".into())
        );
        assert_eq!(selected.pause_on_fullscreen, profile.pause_on_fullscreen);
        assert_eq!(profile.active_key(None), None);
        assert_eq!(profile.active_key(Some("unknown")), None);
        let (legacy, partial) = merge(&saved, BASE.as_bytes()).unwrap();
        assert!(!partial);
        assert_eq!(legacy["customizations"], doc["customizations"]);
        copy["enabled"] = json!(false);
        copy["desktop"]["bindings"]
            .as_object_mut()
            .unwrap()
            .remove("pad:a");
        let input = json!({"customizations":{(a):copy}});
        let (merged, _) = merge(&saved, input.to_string().as_bytes()).unwrap();
        assert_eq!(merged["customizations"][a], copy);
        assert_eq!(merged["customizations"][b], doc["customizations"][b]);
        assert_eq!(
            Profile::parse(&merged.to_string())
                .unwrap()
                .active_key(Some(a)),
            None
        );
        doc["customizations"][a]["desktop"]["toggle"] = json!(["pad:a"]);
        assert!(Profile::parse(&doc.to_string()).is_err());
        let (repaired, partial) = merge(BASE, doc.to_string().as_bytes()).unwrap();
        assert!(partial);
        assert!(repaired["customizations"].get(a).is_none());
        assert_eq!(repaired["customizations"][b], doc["customizations"][b]);
    }

    #[test]
    fn keeps_current_values_for_invalid_or_absent_fields() {
        let current = BASE.replace("1600", "1930");
        let input = json!({
            "desktop":{"enabled":false,"toggleHoldMs":1,"cursor":{"stick":"right","deadZone":0.3,"speed":8000},
              "bindings":{"pad:a":{"type":"mouse","button":"right"},"pad:b":{"type":"keyboard","keys":["bad key"],"mode":"tap"},
                          "pad:guide":{"type":"onScreenKeyboard"}}},
            "foregroundSuspension":{"enabled":true,"executables":["game.exe","bad/path.exe",123]},
            "shift":{"modifier":"pad:a"},"other":true
        });
        let (p, partial) = merge(&current, input.to_string().as_bytes()).unwrap();
        assert!(partial);
        assert_eq!(p["desktop"]["enabled"], false);
        assert_eq!(p["desktop"]["cursor"]["speed"], 1930);
        assert_eq!(p["desktop"]["cursor"]["deadZone"], 0.3);
        assert_eq!(p["desktop"]["bindings"]["pad:a"]["button"], "right");
        assert_eq!(p["desktop"]["bindings"]["pad:b"]["keys"], json!(["Esc"]));
        assert_eq!(p["shift"]["modifier"], "pad:guide");
        assert!(p["desktop"]["bindings"].get("pad:guide").is_none());
        assert_eq!(
            p["foregroundSuspension"]["executables"],
            json!(["game.exe"])
        );
        assert!(p.get("other").is_none());
        assert!(valid(&p));
    }

    #[test]
    fn complete_and_damaged_profiles_preserve_unassigned_buttons() {
        let mut input: Value = serde_json::from_str(BASE).unwrap();
        for layer in ["desktop", "shift"] {
            input[layer]["bindings"]
                .as_object_mut()
                .unwrap()
                .remove("pad:a");
        }
        input["shift"]["modifier"] = json!("pad:a");
        let (p, partial) = merge(BASE, input.to_string().as_bytes()).unwrap();
        assert!(!partial);
        assert_eq!(p, input);
        input["desktop"]["toggleHoldMs"] = json!(-10);
        let (recovered, partial) = merge(BASE, input.to_string().as_bytes()).unwrap();
        assert!(partial);
        assert_eq!(recovered, p);
    }

    #[test]
    fn rejects_incompatible_or_empty_imports() {
        for text in [
            "{",
            "[]",
            "{}",
            r#"{"version":2,"name":"Other"}"#,
            r#"{"unknown":true}"#,
        ] {
            assert!(merge(BASE, text.as_bytes()).is_err());
        }
        assert!(merge(BASE, &vec![0; MAX_PROFILE + 1]).is_err());
    }
}
