use roxmltree::{Document, Node, ParsingOptions};
use std::{
    collections::{HashMap, HashSet},
    fs,
    path::Path,
};

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Control {
    Pad(String),
    PadAxis(String, i32),
    Button(i32),
    Axis(i32, i32),
    Hat(i32, u8),
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Keyboard,
    Keys { keys: Vec<u16>, hold: bool },
    Click { right: bool },
}

pub struct Profile {
    pub device: String,
    pub desktop_on_start: bool,
    pub cursor: Option<Cursor>,
    pub scroll: Option<Cursor>,
    pub controls: Vec<Control>,
    pub toggle: Vec<usize>,
    pub shift: Option<usize>,
    pub desktop: HashMap<usize, Action>,
    pub shift_map: HashMap<usize, Action>,
    pub suspend: HashSet<String>,
}

pub struct Cursor {
    pub horizontal_axis: i32,
    pub dead_zone: f64,
    pub speed: f64,
    pub acceleration: f64,
}

impl Cursor {
    pub fn rate(&self, value: i16) -> f64 {
        let scale = if value < 0 { 32768.0 } else { 32767.0 };
        let normalized = f64::from(value) / scale;
        let travel = (normalized.abs() - self.dead_zone).max(0.0) / (1.0 - self.dead_zone);
        normalized.signum() * travel.powf(self.acceleration) * self.speed
    }
}

impl Profile {
    pub fn load(path: &Path) -> Result<Self, String> {
        let xml =
            fs::read_to_string(path).map_err(|error| format!("{}: {error}", path.display()))?;
        Self::parse(xml.trim_start_matches('\u{feff}'))
            .map_err(|error| format!("{}: {error}", path.display()))
    }

    pub(crate) fn parse(xml: &str) -> Result<Self, String> {
        let options = ParsingOptions {
            nodes_limit: 8192,
            ..Default::default()
        };
        let document =
            Document::parse_with_options(xml, options).map_err(|error| error.to_string())?;
        let root = document.root_element();
        element(
            root,
            "profile",
            &["device", "desktopOnStart"],
            &["dedicatedSticks"],
        )?;
        let dedicated =
            root.attribute("dedicatedSticks").is_some() && boolean(root, "dedicatedSticks")?;
        let mut profile = Self {
            device: attribute(root, "device")?.to_owned(),
            desktop_on_start: boolean(root, "desktopOnStart")?,
            cursor: None,
            scroll: None,
            controls: Vec::new(),
            toggle: Vec::new(),
            shift: None,
            desktop: HashMap::new(),
            shift_map: HashMap::new(),
            suspend: HashSet::new(),
        };
        let mut seen = HashSet::new();
        let mut named_shift = None;
        for section in children(root)? {
            let name = section.tag_name().name();
            if !seen.insert(name) {
                return Err(format!("Duplicate profile section: {name}."));
            }
            match name {
                "toggle" => {
                    element(section, "toggle", &[], &[])?;
                    for node in children(section)? {
                        element(node, "control", &["id"], &[])?;
                        empty(node)?;
                        let index = intern(
                            &mut profile.controls,
                            parse_control(attribute(node, "id")?, dedicated)?,
                        );
                        if profile.toggle.contains(&index) {
                            return Err("Duplicate Desktop shortcut control.".into());
                        }
                        profile.toggle.push(index);
                    }
                }
                "shift" => {
                    element(section, "shift", &[], &["enabled", "control"])?;
                    empty(section)?;
                    let enabled =
                        section.attribute("enabled").is_none() || boolean(section, "enabled")?;
                    if section.attribute("control").is_some() {
                        let control = parse_control(attribute(section, "control")?, dedicated)?;
                        if !matches!(control, Control::Pad(_) | Control::Button(_)) {
                            return Err("Choose a button to hold for Shift.".into());
                        }
                        named_shift = Some(intern(&mut profile.controls, control));
                    }
                    if enabled {
                        profile.shift =
                            Some(named_shift.ok_or("Choose a button to hold for Shift.")?);
                    }
                }
                "foregroundSuspension" => {
                    element(section, name, &["enabled"], &[])?;
                    let enabled = boolean(section, "enabled")?;
                    let mut names = HashSet::new();
                    for node in children(section)? {
                        element(node, "executable", &["name"], &[])?;
                        empty(node)?;
                        let name = attribute(node, "name")?.trim().to_lowercase();
                        if name.len() <= 4
                            || !name.ends_with(".exe")
                            || name.chars().any(|c| c < ' ' || "<>:\"/\\|?*".contains(c))
                        {
                            return Err(format!(
                                "Enter an executable file name such as game.exe: {name}"
                            ));
                        }
                        names.insert(name);
                    }
                    if enabled {
                        if names.is_empty() {
                            return Err("Add at least one executable to enable suspension.".into());
                        }
                        profile.suspend = names;
                    }
                }
                "desktop" | "shiftMap" => {
                    element(section, name, &[], &[])?;
                    let desktop = name == "desktop";
                    let map = if desktop {
                        &mut profile.desktop
                    } else {
                        &mut profile.shift_map
                    };
                    for node in children(section)? {
                        let name = node.tag_name().name();
                        empty(node)?;
                        match name {
                            "leftStickMouse" | "cursor" | "scroll" if desktop => {
                                let (slot, speed) = if name == "scroll" {
                                    (&mut profile.scroll, 60.0)
                                } else {
                                    (&mut profile.cursor, 5000.0)
                                };
                                if slot.is_some() {
                                    return Err(format!("Duplicate pointer mapping: {name}."));
                                }
                                *slot = Some(if name == "leftStickMouse" {
                                    element(node, name, &[], &[])?;
                                    Cursor {
                                        horizontal_axis: 0,
                                        dead_zone: 0.2,
                                        speed: 900.0,
                                        acceleration: 1.0,
                                    }
                                } else {
                                    element(
                                        node,
                                        name,
                                        &["stick", "deadZone", "speed"],
                                        &["acceleration"],
                                    )?;
                                    parse_cursor(node, speed)?
                                });
                            }
                            "bind" | "leftClick" | "rightClick" | "keyboard" => {
                                let action = if name == "bind" {
                                    element(node, "bind", &["control", "keys", "mode"], &[])?;
                                    let hold = match attribute(node, "mode")? {
                                        "tap" => false,
                                        "hold" => true,
                                        mode => {
                                            return Err(format!("Invalid binding mode: {mode}."))
                                        }
                                    };
                                    let keys = attribute(node, "keys")?
                                        .split('+')
                                        .map(parse_key)
                                        .collect::<Result<Vec<_>, _>>()?;
                                    if keys.iter().collect::<HashSet<_>>().len() != keys.len() {
                                        return Err("Duplicate keys in a binding.".into());
                                    }
                                    Action::Keys { keys, hold }
                                } else if name == "keyboard" {
                                    element(node, name, &["control"], &[])?;
                                    Action::Keyboard
                                } else {
                                    element(node, name, &["control"], &[])?;
                                    Action::Click {
                                        right: name == "rightClick",
                                    }
                                };
                                let control = attribute(node, "control")?;
                                let index = intern(
                                    &mut profile.controls,
                                    parse_control(control, dedicated)?,
                                );
                                if map.insert(index, action).is_some() {
                                    return Err(format!("Duplicate binding: {control}."));
                                }
                            }
                            _ => return Err(format!("Unknown {name} mapping.")),
                        }
                    }
                }
                _ => return Err(format!("Unknown profile section: {name}.")),
            }
        }
        if profile.toggle.len() < 2
            || named_shift.is_some_and(|index| profile.toggle.contains(&index))
        {
            return Err(
                "The Desktop shortcut needs at least two controls distinct from Shift.".into(),
            );
        }
        if !seen.contains("shift") && !profile.shift_map.is_empty() {
            return Err("The Shift map requires Shift settings.".into());
        }
        if dedicated
            && !matches!((&profile.cursor, &profile.scroll), (Some(a), Some(b)) if a.horizontal_axis != b.horizontal_axis)
        {
            return Err("Use one stick for the cursor and the other for scrolling.".into());
        }
        for index in profile.toggle.iter().copied().chain(named_shift) {
            if profile.desktop.contains_key(&index) || profile.shift_map.contains_key(&index) {
                return Err("A layer shortcut control is also assigned to an action.".into());
            }
        }
        Ok(profile)
    }

    pub fn control_is_needed(&self, index: usize) -> bool {
        self.desktop.contains_key(&index)
            || self.toggle.contains(&index)
            || self
                .shift
                .is_some_and(|shift| shift == index || self.shift_map.contains_key(&index))
    }
}

fn intern(controls: &mut Vec<Control>, control: Control) -> usize {
    if let Some(index) = controls.iter().position(|candidate| *candidate == control) {
        return index;
    }
    controls.push(control);
    controls.len() - 1
}

fn element(
    node: Node<'_, '_>,
    name: &str,
    required: &[&str],
    optional: &[&str],
) -> Result<(), String> {
    if !node.has_tag_name(name)
        || node.attributes().any(|a| {
            a.namespace().is_some()
                || (!required.contains(&a.name()) && !optional.contains(&a.name()))
        })
    {
        return Err(format!("Invalid <{name}> element."));
    }
    for key in required {
        attribute(node, key)?;
    }
    Ok(())
}

fn children<'a, 'input>(
    node: Node<'a, 'input>,
) -> Result<impl Iterator<Item = Node<'a, 'input>>, String> {
    if node.children().any(|child| {
        !child.is_element()
            && !child.is_comment()
            && !child.text().is_some_and(|text| text.trim().is_empty())
    }) {
        return Err(format!(
            "Unexpected content inside <{}>.",
            node.tag_name().name()
        ));
    }
    Ok(node.children().filter(Node::is_element))
}

fn empty(node: Node<'_, '_>) -> Result<(), String> {
    if children(node)?.next().is_some() {
        return Err(format!("<{}> must be empty.", node.tag_name().name()));
    }
    Ok(())
}

fn parse_control(value: &str, dedicated: bool) -> Result<Control, String> {
    let bad = || format!("Invalid control: {value}.");
    let index = |text: &str| {
        if text.is_empty() || text.len() > 3 || !text.bytes().all(|c| c.is_ascii_digit()) {
            return Err(bad());
        }
        text.parse().map_err(|_| bad())
    };
    let direction = |text| match text {
        "+" => Ok(1),
        "-" => Ok(-1),
        _ => Err(bad()),
    };
    let named = |text: &str| {
        !text.is_empty()
            && text
                .bytes()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    };
    let mut parts = value.split(':');
    let control = match (parts.next(), parts.next(), parts.next(), parts.next()) {
        (Some("pad"), Some(name), None, None) if named(name) => Control::Pad(name.to_owned()),
        (Some("padaxis"), Some(name), Some(sign), None) if named(name) => {
            if dedicated && !matches!(name, "lefttrigger" | "righttrigger") {
                return Err(format!("Stick axes are reserved: {value}."));
            }
            Control::PadAxis(name.to_owned(), direction(sign)?)
        }
        (Some("button"), Some(number), None, None) => Control::Button(index(number)?),
        (Some("axis"), Some(number), Some(sign), None) => {
            if dedicated {
                return Err(format!("Stick axes are reserved: {value}."));
            }
            Control::Axis(index(number)?, direction(sign)?)
        }
        (Some("hat"), Some(number), Some(dir), None) => Control::Hat(
            index(number)?,
            match dir {
                "up" => 1,
                "right" => 2,
                "down" => 4,
                "left" => 8,
                _ => return Err(bad()),
            },
        ),
        _ => return Err(bad()),
    };
    Ok(control)
}

fn parse_key(value: &str) -> Result<u16, String> {
    let name = value.trim().to_ascii_uppercase();
    if let [key] = name.as_bytes() {
        if key.is_ascii_alphanumeric() {
            return Ok(u16::from(*key));
        }
    }
    if let Some(number) = name.strip_prefix('F').and_then(|n| n.parse::<u16>().ok()) {
        if (1..=24).contains(&number) {
            return Ok(0x6f + number);
        }
    }
    Ok(match name.as_str() {
        "ALT" => 0xa4,
        "CTRL" => 0xa2,
        "SHIFT" => 0xa0,
        "WIN" => 0x5b,
        "TAB" => 9,
        "SPACE" => 32,
        "ENTER" => 13,
        "ESC" => 27,
        "BACKSPACE" => 8,
        "LEFT" => 0x25,
        "UP" => 0x26,
        "RIGHT" => 0x27,
        "DOWN" => 0x28,
        "DELETE" => 0x2e,
        _ => return Err(format!("Invalid key: {value}.")),
    })
}

fn attribute<'a>(node: Node<'a, '_>, key: &str) -> Result<&'a str, String> {
    node.attribute(key)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| format!("Missing {key} on <{}>.", node.tag_name().name()))
}

fn boolean(node: Node<'_, '_>, key: &str) -> Result<bool, String> {
    match attribute(node, key)?.trim().to_ascii_lowercase().as_str() {
        "true" => Ok(true),
        "false" => Ok(false),
        _ => Err(format!("{key} must be true or false.")),
    }
}

fn number(node: Node<'_, '_>, key: &str, min: f64, max: f64) -> Result<f64, String> {
    attribute(node, key)?
        .parse::<f64>()
        .ok()
        .filter(|value| (min..=max).contains(value))
        .ok_or_else(|| format!("{key} must be between {min} and {max}."))
}

fn parse_cursor(node: Node<'_, '_>, max_speed: f64) -> Result<Cursor, String> {
    let horizontal_axis = match attribute(node, "stick")? {
        "left" => 0,
        "right" => 2,
        _ => return Err("Cursor stick must be left or right.".into()),
    };
    Ok(Cursor {
        horizontal_axis,
        dead_zone: number(node, "deadZone", 0.0, 0.95)?,
        speed: number(node, "speed", 0.1, max_speed)?,
        acceleration: if node.attribute("acceleration").is_some() {
            number(node, "acceleration", 1.0, 4.0)?
        } else {
            1.0
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loads_existing_profiles_and_curve() {
        let base =
            Profile::parse(include_str!("../../agent/Base.xml").trim_start_matches('\u{feff}'))
                .unwrap();
        assert_eq!(base.desktop.len(), 5);
        assert!(base.shift.is_none());
        assert_eq!(base.scroll.unwrap().horizontal_axis, 2);
        let cursor = base.cursor.unwrap();
        assert_eq!(cursor.rate(1000), 0.0);
        assert_eq!(cursor.rate(-32768), -900.0);
        let legacy = Profile::parse(include_str!("../../agent/Prueba-Captura.xml")).unwrap();
        assert_eq!(legacy.cursor.unwrap().speed, 900.0);
        assert_eq!(legacy.shift_map.len(), 2);
    }
    #[test]
    fn rejects_bad_shortcuts_and_reserved_axes() {
        assert!(Profile::parse(r#"<profile device="*" desktopOnStart="true"><toggle><control id="button:0"/></toggle></profile>"#).is_err());
        assert!(parse_control("padaxis:leftx:+", true).is_err());
        assert_eq!(
            parse_control("button:000", false).unwrap(),
            Control::Button(0)
        );
    }

    #[test]
    fn validates_cursor_acceleration_and_rejects_dtds() {
        let xml = r#"<profile device="*" desktopOnStart="true"><toggle><control id="button:0"/><control id="button:1"/></toggle><desktop><cursor stick="right" deadZone="0.2" speed="900" acceleration="2"/></desktop></profile>"#;
        let cursor = Profile::parse(xml).unwrap().cursor.unwrap();
        assert_eq!(cursor.horizontal_axis, 2);
        assert_eq!(cursor.rate(32767), 900.0);
        assert!(cursor.rate(16384) < 150.0);
        assert!(Profile::parse(&xml.replace("0.2", "NaN")).is_err());
        assert!(Profile::parse(&format!("<!DOCTYPE profile [<!ENTITY x \"x\">]>{xml}")).is_err());
    }
}
