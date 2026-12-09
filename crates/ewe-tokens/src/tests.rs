use super::*;

#[test]
fn builtins_fill_every_colour_role() {
    for (name, t) in [("dark", Tokens::ewe_dark()), ("light", Tokens::ewe_light())] {
        for role in Colors::NAMES {
            let c = t.color.get(role).unwrap();
            assert!(c.a > 0.0, "{name}: {role} stayed transparent — missing from defaults?");
        }
        for k in Sizes::NAMES {
            assert!(t.size.get(k).unwrap() > 0.0, "{name}: size {k} is zero");
        }
        for k in TypeStyles::NAMES {
            let s = t.typography.styles.get(k).unwrap();
            assert!(s.size > 0.0 && s.line_height >= s.size, "{name}: type style {k}");
        }
        assert!(t.motion.dur_base > 0.0);
        assert!(t.shape.primary > 0.0 && t.shape.full > 1000.0);
    }
}

#[test]
fn builtins_match_the_design_system() {
    let d = Tokens::ewe_dark();
    let l = Tokens::ewe_light();
    assert_eq!(d.mode, Mode::Dark);
    assert_eq!(l.mode, Mode::Light);
    assert_eq!(d.scheme.slug, "ewe-dark");
    assert_eq!(l.scheme.slug, "ewe-light");
    // guidelines/40-implementation.md, the colour table
    assert_eq!(d.color.surface_base.to_hex(), "#0b0a08");
    assert_eq!(l.color.surface_base.to_hex(), "#f4f2ee");
    assert_eq!(d.color.accent.to_hex(), "#eeb407");
    assert_eq!(d.color.accent_text.to_hex(), "#f8c23a");
    assert_eq!(l.color.accent_text.to_hex(), "#805708");
    assert_eq!(d.size.control_md, 28.0);
    assert_eq!(d.shape.primary, 8.0);
    assert_eq!(d.shape.rounded, 10.0);
    assert_eq!(d.typography.styles.body.size, 13.0);
    assert_eq!(d.typography.styles.body.line_height, 18.0);
    assert_eq!(d.typography.sans[0], "Geist");
    assert_eq!(d.motion.dur_fast, 150.0);
}

#[test]
fn text_contrast_holds_on_every_surface() {
    for t in [Tokens::ewe_dark(), Tokens::ewe_light()] {
        let c = &t.color;
        for s in [c.surface_base, c.surface_raised, c.surface_overlay, c.surface_sunken] {
            assert!(c.text_primary.contrast(s) >= 4.5);
            assert!(c.text_secondary.contrast(s) >= 4.5);
        }
        assert!(c.on_accent.contrast(c.accent) >= 4.5);
    }
}

#[test]
fn alpha_colours_are_qt_argb() {
    let c = Rgba::parse("#66020202").unwrap();
    assert!((c.a - 0x66 as f32 / 255.0).abs() < 1e-6);
    assert!((c.r - 2.0 / 255.0).abs() < 1e-6);
    assert_eq!(Rgba::parse("#fff").unwrap(), Rgba::from_rgba8(255, 255, 255, 255));
    assert!(Rgba::parse("eeb407").is_none());
    assert!(Rgba::parse("#eeb40").is_none());
    assert!(Rgba::parse("#gggggg").is_none());
    let scrim = Tokens::ewe_dark().color.scrim;
    assert!(scrim.a > 0.5 && scrim.a < 0.7);
}

#[test]
fn a_partial_file_keeps_the_defaults() {
    let t = Tokens::from_json(
        r##"{"version":3,"input":{"variant":"light"},"color":{"accent":"#7aa2f7"},"size":{"control-md":32}}"##,
    )
    .unwrap();
    assert_eq!(t.mode, Mode::Light);
    assert_eq!(t.color.accent.to_hex(), "#7aa2f7");
    // the rest is Ewe Light, not Ewe Dark
    assert_eq!(t.color.surface_base, Tokens::ewe_light().color.surface_base);
    assert_eq!(t.size.control_md, 32.0);
    assert_eq!(t.size.control_lg, Tokens::ewe_light().size.control_lg);
}

#[test]
fn only_version_3_is_read() {
    assert!(Tokens::from_json(r#"{"version":2,"color":{}}"#).is_none());
    assert!(Tokens::from_json(r#"{"version":3}"#).is_none());
    assert!(Tokens::from_json("nope").is_none());
    assert!(Tokens::read(Path::new("/nonexistent/theme-tokens.json")).is_none());
}

#[test]
fn null_shadow_means_none() {
    let t = Tokens::from_json(r#"{"version":3,"color":{},"shadow":{"shadow-sm":null}}"#).unwrap();
    assert!(t.shadow.sm.is_none());
    assert!(t.shadow.float.is_some());
}

#[test]
fn motion_is_read_as_written() {
    // ewe-theme divides the table by the speed itself: never twice
    let mut m = Tokens::ewe_dark().motion;
    assert_eq!(m.base(), Duration::from_millis(200));
    m.speed = 2.0;
    assert_eq!(m.base(), Duration::from_millis(200), "speed is already in dur_base");
    m.dur_base = 100.0;
    assert_eq!(m.base(), Duration::from_millis(100));
    // Reduce motion: fades keep their time, movement does not travel
    m.reduce_motion = true;
    assert_eq!(m.fast(), Duration::from_millis(150));
    assert_eq!(m.travel(m.base()), Duration::ZERO);
    m.reduce_motion = false;
    assert_eq!(m.travel(m.base()), Duration::from_millis(100));
    let still = m.still();
    assert_eq!((still.fast(), still.base(), still.slow()), (Duration::ZERO, Duration::ZERO, Duration::ZERO));
    assert_eq!(Easing::OutCubic.apply(0.0), 0.0);
    assert_eq!(Easing::OutCubic.apply(1.0), 1.0);
    assert!(Easing::InOutCubic.apply(0.5) - 0.5 < 1e-6);
    // no overshoot anywhere
    for i in 0..=100 {
        let t = i as f32 / 100.0;
        for e in [Easing::Linear, Easing::OutCubic, Easing::InOutCubic] {
            let y = e.apply(t);
            assert!((0.0..=1.0).contains(&y));
        }
    }
}

#[test]
fn the_live_file_parses_when_present() {
    // On an ewe machine this is the person's real scheme; elsewhere it is skipped.
    if let Some(t) = Tokens::read(&tokens_path()) {
        assert!(t.color.text_primary.a > 0.0);
    }
}

#[test]
fn watch_sees_an_atomic_rename() {
    use std::sync::{Arc, Mutex};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join(FILE_NAME);
    std::fs::write(&path, ewe_theme::builtin_tokens_json("ewe-dark").unwrap()).unwrap();
    let seen: Arc<Mutex<Vec<Mode>>> = Arc::default();
    let s = seen.clone();
    let _w = watch(path.clone(), move |t| s.lock().unwrap().push(t.map(|t| t.mode).unwrap_or_default())).unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let tmp = dir.path().join("theme-tokens.json.tmp");
    std::fs::write(&tmp, ewe_theme::builtin_tokens_json("ewe-light").unwrap()).unwrap();
    std::fs::rename(&tmp, &path).unwrap();
    // one coalesced callback, then quiet (our own read must not trigger another)
    std::thread::sleep(SETTLE * 4);
    let got = seen.lock().unwrap().clone();
    assert_eq!(got, vec![Mode::Light], "got {got:?}");
}

#[test]
fn accent_presets_are_read_with_fallback() {
    // design/system/components/AccentPicker: Ewellow (default) … Stone, nine in all
    for t in [Tokens::ewe_dark(), Tokens::ewe_light()] {
        let p = &t.accent_presets;
        assert_eq!(p.len(), 9);
        assert_eq!(p[0].name, "Ewellow");
        assert_eq!(p[0].color.to_hex(), "#eeb407");
        assert_eq!(p[8].name, "Stone");
    }
    // a file without the key keeps the built-in list; a preset without ink gets a readable one
    let base: serde_json::Value = serde_json::from_str(&ewe_theme::builtin_tokens_json("ewe-dark").unwrap()).unwrap();
    let mut v = base.clone();
    v.as_object_mut().unwrap().remove("accent_presets");
    assert_eq!(Tokens::from_value(&v).unwrap().accent_presets.len(), 9);
    let mut v = base;
    v["accent_presets"] = serde_json::json!([{"name": "Night", "hex": "#101030"}, {"name": "bad"}]);
    let p = Tokens::from_value(&v).unwrap().accent_presets;
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].ink.to_hex(), "#ffffff");
}

#[test]
fn linear_gradients_are_read_with_their_angle_and_stops() {
    let d = Tokens::ewe_dark();
    let g = &d.gradient.ewellow;
    assert_eq!(g.angle, 135.0);
    assert_eq!(g.stops.len(), 2);
    assert_eq!(g.stops[0].0, 0.0);
    assert_eq!(g.stops[1].0, 1.0);
    assert_eq!(g.stops[0].1, Rgba::parse("#f3bb28").unwrap());
    // ember follows the scheme: dark in Ewe Dark, light in Ewe Light
    let light = Tokens::ewe_light();
    assert!(light.gradient.ember.stops[0].1.luminance() > d.gradient.ember.stops[0].1.luminance());
}

#[test]
fn builtins_are_the_engines_ewe_dark_and_ewe_light() {
    // the fallback is the same derivation a fresh ewe writes (RFC-016 §7)
    for (slug, t) in [("ewe-dark", Tokens::ewe_dark()), ("ewe-light", Tokens::ewe_light())] {
        let json = ewe_theme::builtin_tokens_json(slug).unwrap();
        assert_eq!(Tokens::from_json(&json).as_ref(), Some(t), "{slug}");
    }
}

#[test]
fn the_lock_look_is_ewe_dark_in_the_persons_look() {
    let d = tempfile::tempdir().unwrap();
    let conf = d.path().join("ewe.conf");
    // someone on Ewe Light with a blue accent, larger text and more contrast
    std::fs::write(
        &conf,
        "[desktop.theme]\nscheme = \"ewe-light\"\naccent = \"#2f7fe0\"\n\n[desktop.accessibility]\ntext_scale = 130\nincrease_contrast = true\n",
    )
    .unwrap();
    let t = Tokens::ewe_dark_look(&conf);
    assert_eq!(t.mode, Mode::Dark, "always dark");
    assert_eq!(t.scheme.slug, "ewe-dark");
    assert_ne!(t.color.accent, Tokens::ewe_dark().color.accent, "the person's accent, not Ewellow");
    assert_eq!(t.accessibility.text_scale, 130.0, "their text size (percent)");
    assert!(t.accessibility.increase_contrast, "their contrast");
    assert_eq!(
        t.color.surface_base,
        {
            let mut plain = d.path().join("plain.conf");
            std::fs::write(&plain, "[desktop.theme]\naccent = \"#2f7fe0\"\n").unwrap();
            plain = plain.canonicalize().unwrap();
            Tokens::ewe_dark_look(&plain).color.surface_base
        },
        "Ewe Dark's surfaces, whatever the scheme"
    );
    // no ewe.conf at all: plain Ewe Dark
    let none = Tokens::ewe_dark_look(&d.path().join("missing.conf"));
    assert_eq!(none.color.accent, Tokens::ewe_dark().color.accent);
    assert_eq!(none.mode, Mode::Dark);
}
