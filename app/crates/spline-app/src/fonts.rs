//! Font setup: Roboto Flex static instances (regular, medium, semibold, bold,
//! wide heading and display cuts), Montserrat Medium for clock/time text, and
//! Phosphor icons (regular, bold, fill).

use eframe::egui::{self, FontData, FontDefinitions, FontFamily, FontId};

pub const ICON_REGULAR: &str = "phosphor";
pub const FAMILY_DISPLAY: &str = "spline-display";
pub const FAMILY_HEADING: &str = "spline-heading";
pub const FAMILY_MEDIUM: &str = "spline-medium";
pub const FAMILY_SEMIBOLD: &str = "spline-semibold";
pub const FAMILY_BOLD: &str = "spline-bold";
pub const FAMILY_TIME: &str = "spline-time";
pub const FAMILY_TIME_MEDIUM: &str = "spline-time-medium";
pub const FAMILY_ICON_BOLD: &str = "spline-icons-bold";
pub const FAMILY_ICON_FILL: &str = "spline-icons-fill";

fn data(bytes: &'static [u8]) -> FontData {
    let mut d = FontData::from_static(bytes);
    d.index = 0;
    d
}

pub fn install(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    let regular = data(include_bytes!(
        "../../../assets/fonts/RobotoFlex-Regular.ttf"
    ));
    fonts.font_data.insert("RF-Regular".into(), regular.into());
    fonts.font_data.insert(
        "RF-Medium".into(),
        data(include_bytes!(
            "../../../assets/fonts/RobotoFlex-Medium.ttf"
        ))
        .into(),
    );
    fonts.font_data.insert(
        "RF-SemiBold".into(),
        data(include_bytes!(
            "../../../assets/fonts/RobotoFlex-SemiBold.ttf"
        ))
        .into(),
    );
    fonts.font_data.insert(
        "RF-Bold".into(),
        data(include_bytes!("../../../assets/fonts/RobotoFlex-Bold.ttf")).into(),
    );
    fonts.font_data.insert(
        "RF-Heading".into(),
        data(include_bytes!(
            "../../../assets/fonts/RobotoFlex-Heading.ttf"
        ))
        .into(),
    );
    fonts.font_data.insert(
        "RF-Display".into(),
        data(include_bytes!(
            "../../../assets/fonts/RobotoFlex-Display.ttf"
        ))
        .into(),
    );
    fonts.font_data.insert(
        "Montserrat-Medium".into(),
        data(include_bytes!(
            "../../../assets/fonts/Montserrat-Medium.ttf"
        ))
        .into(),
    );
    fonts.font_data.insert(
        "Montserrat-SemiBold".into(),
        data(include_bytes!(
            "../../../assets/fonts/Montserrat-SemiBold.ttf"
        ))
        .into(),
    );

    egui_phosphor::add_to_fonts(&mut fonts, egui_phosphor::Variant::Regular);
    fonts.font_data.insert(
        "PhosphorBold".into(),
        FontData::from_static(egui_phosphor::variants::bytes::bold::FONT).into(),
    );
    fonts.font_data.insert(
        "PhosphorFill".into(),
        FontData::from_static(egui_phosphor::variants::bytes::fill::FONT).into(),
    );

    // Default proportional family uses Roboto Flex Regular first, then the
    // bundled default fonts as fallbacks for missing glyphs.
    let defaults: Vec<String> = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut with_regular = vec!["RF-Regular".to_string()];
    with_regular.extend(defaults.iter().cloned());
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .clone_from(&with_regular);

    // Re-order icon fonts so icons resolve after the text font.
    let family = |first: &str, extra: &[&str]| -> Vec<String> {
        let mut out = vec![first.to_string()];
        for e in extra {
            out.push((*e).to_string());
        }
        out.push("RF-Regular".to_string());
        out.extend(defaults.iter().cloned());
        out
    };
    fonts.families.insert(
        FontFamily::Name(FAMILY_MEDIUM.into()),
        family("RF-Medium", &[]),
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_SEMIBOLD.into()),
        family("RF-SemiBold", &[]),
    );
    fonts
        .families
        .insert(FontFamily::Name(FAMILY_BOLD.into()), family("RF-Bold", &[]));
    fonts.families.insert(
        FontFamily::Name(FAMILY_HEADING.into()),
        family("RF-Heading", &[]),
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_DISPLAY.into()),
        family("RF-Display", &[]),
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_TIME.into()),
        family("Montserrat-SemiBold", &["Montserrat-Medium"]),
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_TIME_MEDIUM.into()),
        family("Montserrat-Medium", &[]),
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_ICON_BOLD.into()),
        vec!["PhosphorBold".into()],
    );
    fonts.families.insert(
        FontFamily::Name(FAMILY_ICON_FILL.into()),
        vec!["PhosphorFill".into()],
    );

    ctx.set_fonts(fonts);
}

pub fn body(size: f32) -> FontId {
    FontId::new(size, FontFamily::Proportional)
}

pub fn medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_MEDIUM.into()))
}

pub fn semibold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_SEMIBOLD.into()))
}

pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_BOLD.into()))
}

pub fn heading(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_HEADING.into()))
}

pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_DISPLAY.into()))
}

pub fn time(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_TIME.into()))
}

/// Montserrat Medium (500): fullscreen artist row and time labels.
pub fn time_medium(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_TIME_MEDIUM.into()))
}

pub fn icon_regular(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(ICON_REGULAR.into()))
}

pub fn icon_bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_ICON_BOLD.into()))
}

pub fn icon_fill(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(FAMILY_ICON_FILL.into()))
}
