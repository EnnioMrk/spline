use spline_core::theme::{load_theme_from, parse_ini, LayoutMetrics, ThemeMode, ThemeTokens};

#[test]
fn parses_color_ini_sections() {
    let sections =
        parse_ini("[Base]\ntext = f4f7ff\n; comment\nmain=090c14\n\n[Light]\ntext = 0f1524\n");
    assert_eq!(sections["Base"]["text"], "f4f7ff");
    assert_eq!(sections["Base"]["main"], "090c14");
    assert_eq!(sections["Light"]["text"], "0f1524");
}

#[test]
fn dark_tokens_come_from_base_section() {
    let ini = include_str!("../../../../theme/color.ini");
    let dark = ThemeTokens::from_ini(ini, ThemeMode::Dark).unwrap();
    assert_eq!(dark.bg, spline_core::theme::Color::rgb(0x09, 0x0c, 0x14));
    assert_eq!(
        dark.surface,
        spline_core::theme::Color::rgb(0x0e, 0x13, 0x1f)
    );
    assert_eq!(
        dark.primary,
        spline_core::theme::Color::rgb(0x0e, 0x13, 0x1f)
    );
    assert_eq!(dark.text, spline_core::theme::Color::rgb(0xf4, 0xf7, 0xff));
    assert_eq!(
        dark.accent,
        spline_core::theme::Color::rgb(0x9d, 0xbb, 0xff)
    );
    assert_eq!(dark.red, spline_core::theme::Color::rgb(0xf2, 0x6b, 0x6b));
    assert_eq!(dark.panel, spline_core::theme::Color::rgb(0x1a, 0x22, 0x35));
    assert_eq!(
        dark.elevated,
        spline_core::theme::Color::rgb(0x15, 0x1c, 0x2d)
    );
    assert_eq!(dark.text_2.a, 184);
    assert_eq!(dark.text_3.a, 128);
}

#[test]
fn light_tokens_come_from_light_section() {
    let ini = include_str!("../../../../theme/color.ini");
    let light = ThemeTokens::from_ini(ini, ThemeMode::Light).unwrap();
    assert_eq!(light.bg, spline_core::theme::Color::rgb(0xe6, 0xeb, 0xf5));
    assert_eq!(
        light.primary,
        spline_core::theme::Color::rgb(0xf4, 0xf7, 0xfc)
    );
    assert_eq!(light.text, spline_core::theme::Color::rgb(0x0f, 0x15, 0x24));
    assert_eq!(
        light.accent,
        spline_core::theme::Color::rgb(0x31, 0x57, 0xff)
    );
    assert_eq!(light.red, spline_core::theme::Color::rgb(0xd9, 0x43, 0x43));
    assert_eq!(
        light.surface,
        spline_core::theme::Color::rgb(0xf4, 0xf7, 0xfc)
    );
    assert_eq!(
        light.elevated,
        spline_core::theme::Color::rgb(0xe2, 0xe8, 0xf3)
    );
    assert_eq!(light.text_2.a, 184);
    assert_eq!(light.text_3.a, 133);
}

#[test]
fn missing_section_or_key_is_an_error() {
    assert!(ThemeTokens::from_ini("[Base]\ntext=f4f7ff\n", ThemeMode::Dark).is_err());
    let err = ThemeTokens::from_ini("[Light]\ntext=0f1524\n", ThemeMode::Dark).unwrap_err();
    assert!(matches!(
        err,
        spline_core::theme::ThemeError::MissingSection(_)
    ));
    let dark = ThemeTokens::from_ini(
        "[Base]\nmain=090c14\nsidebar=0e131f\nplayer=0e131f\ncard=151c2d\nselected-row=1a2235\ntext=f4f7ff\nsubtext=b7c3dc\nbutton=9dbbff\ntab-active=9dbbff\nnotification-error=f26b6b\nmisc=1a2235\n",
        ThemeMode::Dark,
    );
    assert!(dark.is_ok());
}

#[test]
fn embedded_and_file_theme_match() {
    let dark = ThemeTokens::embedded(ThemeMode::Dark);
    let (loaded, _) = spline_core::theme::load_runtime_theme(ThemeMode::Dark);
    assert_eq!(dark, loaded);
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../theme/color.ini");
    let from_file = load_theme_from(&path, ThemeMode::Dark).unwrap();
    assert_eq!(dark, from_file);
}

#[test]
fn hex_parsing_accepts_short_forms() {
    use spline_core::theme::Color;
    assert_eq!(Color::from_hex("#090c14"), Some(Color::rgb(9, 12, 20)));
    assert_eq!(Color::from_hex("090c14"), Some(Color::rgb(9, 12, 20)));
    assert_eq!(Color::from_hex("#09c"), None);
    assert_eq!(
        Color::from_hex("#ffffff80"),
        Some(Color::rgba(255, 255, 255, 128))
    );
    assert_eq!(Color::from_hex("zzz"), None);
}

#[test]
fn layout_metrics_match_shell_css() {
    let m = LayoutMetrics::default();
    assert_eq!(m.inset, 6.0);
    assert_eq!(m.rail_width, 56.0);
    assert_eq!(m.header_height, 28.0);
    assert_eq!(m.player_height, 66.0);
    assert_eq!(m.gap, 6.0);
    assert_eq!(m.shell_radius, 12.0);
    assert_eq!(m.panel_radius, 14.0);

    let vp = (1180.0, 760.0);
    assert_eq!(m.shell_rect(vp), (6.0, 6.0, 1168.0, 748.0));
    assert_eq!(m.rail_rect(vp), (6.0, 6.0, 56.0, 748.0));
    let (mx, my, mw, mh) = m.main_rect(vp);
    assert_eq!((mx, my, mw, mh), (68.0, 6.0, 1106.0, 748.0));
    let (px, py, pw, ph) = m.player_rect(vp);
    assert_eq!((px, py, pw, ph), (68.0, 6.0 + 748.0 - 66.0, 1106.0, 66.0));
    let (page_x, page_y, page_w, page_h) = m.page_rect(vp);
    assert_eq!(page_x, 68.0);
    assert_eq!(page_y, 6.0 + 28.0 + 4.0);
    assert_eq!(page_w, 1106.0);
    assert_eq!(page_h, 748.0 - 32.0 - 4.0 - 66.0);
}
