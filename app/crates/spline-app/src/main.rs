//! Spline desktop app entry point (native Rust, eframe/egui + wgpu).
#![cfg_attr(target_os = "windows", windows_subsystem = "windows")]
#![allow(deprecated)]
#![allow(dead_code)]
#![allow(unused_assignments)]
#![allow(
    clippy::similar_names,
    clippy::many_single_char_names,
    clippy::unused_self,
    clippy::items_after_statements,
    clippy::items_after_test_module,
    clippy::if_same_then_else,
    clippy::match_same_arms,
    clippy::collapsible_if,
    clippy::collapsible_else_if,
    clippy::manual_let_else,
    clippy::bool_to_int_with_if,
    clippy::nonminimal_bool,
    clippy::used_underscore_binding,
    clippy::cast_lossless,
    clippy::unnecessary_cast,
    clippy::redundant_else,
    clippy::uninlined_format_args,
    clippy::manual_clamp,
    clippy::ignored_unit_patterns,
    clippy::needless_return,
    clippy::single_match_else,
    clippy::option_if_let_else,
    clippy::struct_field_names,
    clippy::unnecessary_wraps,
    clippy::needless_bool,
    clippy::bool_comparison,
    clippy::comparison_chain,
    clippy::manual_range_contains,
    clippy::len_zero,
    clippy::needless_borrow,
    clippy::redundant_closure,
    clippy::redundant_closure_for_method_calls,
    clippy::wildcard_imports,
    clippy::explicit_auto_deref,
    clippy::borrowed_box,
    clippy::ptr_arg,
    clippy::useless_vec,
    clippy::needless_collect,
    clippy::explicit_iter_loop,
    clippy::unnecessary_to_owned,
    clippy::case_sensitive_file_extension_comparisons,
    clippy::suboptimal_flops,
    clippy::float_cmp_const,
    clippy::modulo_one,
    clippy::let_and_return,
    clippy::question_mark,
    clippy::only_used_in_recursion,
    clippy::wrong_self_convention,
    clippy::from_over_into,
    clippy::new_without_default,
    clippy::upper_case_acronyms,
    clippy::enum_variant_names,
    clippy::trivially_copy_pass_by_ref,
    clippy::ref_option,
    clippy::must_use_candidate,
    clippy::missing_const_for_fn,
    clippy::doc_markdown,
    clippy::if_not_else
)]

mod app;
mod artist;
mod assets;
mod auth;
mod backend_worker;
mod browse;
mod collection;
mod covers;
mod credits;
mod effects;
mod fonts;
mod fullscreen;
mod home;
mod i18n;
mod library;
mod logging;
mod mini;
mod native;
mod overlays;
mod queue;
mod search;
mod show;
mod side;
mod state;
mod ui;
mod userprofile;

use eframe::egui;
use spline_core::backend;
use spline_core::theme::ThemeMode;

fn load_icon() -> Option<egui::IconData> {
    let img = image::open(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/icon.png"
    ))
    .ok()?
    .to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result {
    let log_path = logging::init_logging();
    if !native::skip_single_instance() && !native::acquire_single_instance() {
        tracing::info!(
            log = %log_path.display(),
            "spline: another instance is running; requested focus"
        );
        return Ok(());
    }
    let use_mock = backend::use_mock_from_env();
    let mock_signed_out = use_mock && backend::mock_signed_out_from_env();
    let backend = backend::create(use_mock);
    let backend: Box<dyn backend::Backend> = if use_mock {
        backend
    } else {
        Box::new(backend_worker::WorkerBackend::spawn(backend))
    };
    let mode = std::env::var("SPLINE_THEME")
        .ok()
        .and_then(|v| ThemeMode::parse(&v))
        .unwrap_or(ThemeMode::Dark);

    let (win_w, win_h, fixed_origin) =
        match std::env::var("SPLINE_WINDOW_SIZE").ok().and_then(|v| {
            let (w, h) = v.split_once('x')?;
            Some((w.parse::<f32>().ok()?, h.parse::<f32>().ok()?))
        }) {
            Some((w, h)) if w > 100.0 && h > 100.0 => (w, h, true),
            _ => (1180.0, 760.0, false),
        };
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Spline")
        .with_app_id("vip.ennio.spline")
        .with_inner_size([win_w, win_h])
        .with_min_inner_size([900.0, 600.0])
        .with_decorations(false)
        .with_transparent(true);
    if fixed_origin {
        viewport = viewport.with_position([0.0, 0.0]);
    }
    if let Some(icon) = load_icon() {
        viewport = viewport.with_icon(icon);
    }

    let options = eframe::NativeOptions {
        viewport,
        renderer: eframe::Renderer::Wgpu,
        centered: true,
        ..Default::default()
    };

    tracing::info!(
        identity = "Spline",
        id = "vip.ennio.spline",
        backend = if use_mock { "mock" } else { "real" },
        signed_out = mock_signed_out,
        log = %log_path.display(),
        "spline: boot"
    );

    eframe::run_native(
        "Spline",
        options,
        Box::new(move |cc| {
            let app = app::SplineApp::new(cc, backend, mode);
            tracing::info!("spline: run loop starting (eframe/egui wgpu)");
            Ok(Box::new(app))
        }),
    )
}
