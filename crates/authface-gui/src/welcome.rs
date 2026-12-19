use std::cell::Cell;
use std::f64::consts::PI;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::{Duration, Instant};

use cairo::{Context, LineCap, LineJoin, LinearGradient};
use face_auth_core::i18n::{Locale, WelcomeMessages};
use gtk4::prelude::*;
use gtk4::{gdk, glib};
use libadwaita::prelude::*;

const SLIDE_COUNT: usize = 4;
const ILLUS_SIZE: i32 = 168;

fn welcome_marker_path() -> PathBuf {
    dirs::state_dir()
        .or_else(dirs::config_dir)
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("authface")
        .join("welcome-seen")
}

pub fn has_seen_welcome() -> bool {
    welcome_marker_path().exists()
}

pub fn mark_welcome_seen() {
    let path = welcome_marker_path();
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let _ = std::fs::write(path, "1\n");
}

#[derive(Clone, Copy)]
enum SlideArt {
    WelcomeHero,
    InfraredSensor,
    ManageFaces,
    ReadyCheck,
}

/// Present a GNOME Tour / Bottles-style onboarding dialog with an animated
/// `AdwCarousel`, indicator dots in the header bar, circular overlay arrows,
/// keyboard arrow navigation, and a context-aware final call to action.
pub fn present_welcome_dialog<F>(
    parent: &libadwaita::ApplicationWindow,
    locale: Locale,
    has_faces: bool,
    on_enroll_first: F,
) where
    F: Fn() + 'static,
{
    let w: WelcomeMessages = locale.welcome_messages();
    let on_enroll_first = Rc::new(on_enroll_first);

    let carousel = libadwaita::Carousel::builder()
        .hexpand(true)
        .vexpand(true)
        .interactive(true)
        .allow_mouse_drag(true)
        .allow_scroll_wheel(true)
        .build();

    let dots = libadwaita::CarouselIndicatorDots::builder()
        .carousel(&carousel)
        .build();

    let skip_button = gtk4::Button::builder()
        .label(w.skip)
        .use_underline(true)
        .css_classes(vec!["flat".to_string()])
        .build();

    let header = libadwaita::HeaderBar::builder()
        .centering_policy(libadwaita::CenteringPolicy::Strict)
        .title_widget(&dots)
        .build();
    header.pack_start(&skip_button);

    let prev_btn = gtk4::Button::builder()
        .icon_name("go-previous-symbolic")
        .tooltip_text(w.previous_tooltip)
        .halign(gtk4::Align::Start)
        .valign(gtk4::Align::Center)
        .margin_start(12)
        .css_classes(vec!["circular".to_string()])
        .visible(false)
        .build();

    let next_btn = gtk4::Button::builder()
        .icon_name("go-next-symbolic")
        .tooltip_text(w.next_tooltip)
        .halign(gtk4::Align::End)
        .valign(gtk4::Align::Center)
        .margin_end(12)
        .css_classes(vec!["circular".to_string()])
        .build();

    let start_instant = Instant::now();
    let running = Rc::new(Cell::new(true));
    let areas: Rc<Vec<gtk4::DrawingArea>> = Rc::new(
        [
            SlideArt::WelcomeHero,
            SlideArt::InfraredSensor,
            SlideArt::ManageFaces,
            SlideArt::ReadyCheck,
        ]
        .into_iter()
        .map(|art| make_animated_art(art, start_instant))
        .collect(),
    );

    let final_button_label = if has_faces {
        w.slide4_ready_button
    } else {
        w.slide4_empty_button
    };
    let final_button = gtk4::Button::builder()
        .label(final_button_label)
        .use_underline(true)
        .halign(gtk4::Align::Center)
        .margin_top(20)
        .css_classes(vec!["suggested-action".to_string(), "pill".to_string()])
        .build();

    let slides = [
        build_slide(&areas[0], w.slide1_title, w.slide1_body, None),
        build_slide(&areas[1], w.slide2_title, w.slide2_body, None),
        build_slide(&areas[2], w.slide3_title, w.slide3_body, None),
        build_slide(
            &areas[3],
            if has_faces {
                w.slide4_ready_title
            } else {
                w.slide4_empty_title
            },
            if has_faces {
                w.slide4_ready_body
            } else {
                w.slide4_empty_body
            },
            Some(&final_button),
        ),
    ];

    for slide in &slides {
        carousel.append(slide);
    }

    let overlay = gtk4::Overlay::builder()
        .child(&carousel)
        .hexpand(true)
        .vexpand(true)
        .build();
    overlay.add_overlay(&prev_btn);
    overlay.add_overlay(&next_btn);

    let toolbar = libadwaita::ToolbarView::builder().content(&overlay).build();
    toolbar.add_top_bar(&header);

    let dialog = libadwaita::Dialog::builder()
        .content_width(520)
        .content_height(520)
        .child(&toolbar)
        .build();

    // Update overlay arrow and Skip visibility when the carousel position changes.
    let prev_ref = prev_btn.clone();
    let next_ref = next_btn.clone();
    let skip_ref = skip_button.clone();
    let update_nav = move |pos: f64| {
        let idx = pos.round() as usize;
        prev_ref.set_visible(idx > 0);
        next_ref.set_visible(idx + 1 < SLIDE_COUNT);
        skip_ref.set_visible(idx + 1 < SLIDE_COUNT);
    };
    update_nav(0.0);

    carousel.connect_position_notify(move |c| {
        update_nav(c.position());
    });

    // Previous / Next button clicks.
    let c_prev = carousel.clone();
    prev_btn.connect_clicked(move |_| {
        let idx = (c_prev.position().round() as usize).saturating_sub(1);
        let page = c_prev.nth_page(idx as u32);
        c_prev.scroll_to(&page, true);
    });

    let c_next = carousel.clone();
    next_btn.connect_clicked(move |_| {
        let idx = ((c_next.position().round() as usize) + 1).min(SLIDE_COUNT - 1);
        let page = c_next.nth_page(idx as u32);
        c_next.scroll_to(&page, true);
    });

    // Keyboard Left/Right navigation inside the dialog.
    let key_ctrl = gtk4::EventControllerKey::new();
    let c_key = carousel.clone();
    key_ctrl.connect_key_pressed(move |_, key, _, _| match key {
        gdk::Key::Left => {
            let cur = c_key.position().round() as usize;
            if cur > 0 {
                let page = c_key.nth_page((cur - 1) as u32);
                c_key.scroll_to(&page, true);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        }
        gdk::Key::Right => {
            let cur = c_key.position().round() as usize;
            if cur + 1 < SLIDE_COUNT {
                let page = c_key.nth_page((cur + 1) as u32);
                c_key.scroll_to(&page, true);
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        }
        _ => glib::Propagation::Proceed,
    });
    dialog.add_controller(key_ctrl);

    // Skip button closes cleanly.
    let d_skip = dialog.clone();
    skip_button.connect_clicked(move |_| {
        mark_welcome_seen();
        d_skip.close();
    });

    // Final CTA button: either enroll first face or simply continue.
    let d_final = dialog.clone();
    let enroll_cb = Rc::clone(&on_enroll_first);
    final_button.connect_clicked(move |_| {
        mark_welcome_seen();
        d_final.close();
        if !has_faces {
            enroll_cb();
        }
    });

    // Stop the 60fps animation timer as soon as the dialog closes.
    let running_close = Rc::clone(&running);
    dialog.connect_closed(move |_| {
        running_close.set(false);
        mark_welcome_seen();
    });

    // Drive smooth Cairo animations only while the dialog is open and animations
    // are enabled in GNOME Settings.
    let animations_on = gtk4::Settings::default()
        .map(|s| s.is_gtk_enable_animations())
        .unwrap_or(true);
    if animations_on {
        let areas_tick = Rc::clone(&areas);
        let running_tick = Rc::clone(&running);
        let carousel_tick = carousel.clone();
        glib::timeout_add_local(Duration::from_millis(16), move || {
            if !running_tick.get() {
                return glib::ControlFlow::Break;
            }
            let pos = carousel_tick.position();
            let lo = (pos.floor().max(0.0) as usize).min(SLIDE_COUNT - 1);
            let hi = (pos.ceil().max(0.0) as usize).min(SLIDE_COUNT - 1);
            areas_tick[lo].queue_draw();
            if hi != lo {
                areas_tick[hi].queue_draw();
            }
            glib::ControlFlow::Continue
        });
    }

    dialog.present(Some(parent));
}

fn build_slide(
    art: &gtk4::DrawingArea,
    title: &str,
    body: &str,
    cta: Option<&gtk4::Button>,
) -> gtk4::Box {
    let container = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(12)
        .valign(gtk4::Align::Center)
        .halign(gtk4::Align::Center)
        .hexpand(true)
        .vexpand(true)
        .margin_top(12)
        .margin_bottom(36)
        .margin_start(48)
        .margin_end(48)
        .build();

    container.append(art);

    let head = gtk4::Label::builder()
        .label(title)
        .justify(gtk4::Justification::Center)
        .wrap(true)
        .margin_top(20)
        .css_classes(vec!["title-1".to_string()])
        .build();
    container.append(&head);

    let desc = gtk4::Label::builder()
        .label(body)
        .justify(gtk4::Justification::Center)
        .wrap(true)
        .max_width_chars(40)
        .margin_top(6)
        .css_classes(vec!["body".to_string(), "dim-label".to_string()])
        .build();
    container.append(&desc);

    if let Some(button) = cta {
        container.append(button);
    }

    container
}

fn make_animated_art(art: SlideArt, start: Instant) -> gtk4::DrawingArea {
    let area = gtk4::DrawingArea::builder()
        .content_width(ILLUS_SIZE)
        .content_height(ILLUS_SIZE)
        .halign(gtk4::Align::Center)
        .valign(gtk4::Align::Center)
        .build();

    area.set_draw_func(move |_area, cr, width, height| {
        let size = (width.min(height) as f64).max(1.0);
        let animations_on = gtk4::Settings::default()
            .map(|s| s.is_gtk_enable_animations())
            .unwrap_or(true);
        let t = if animations_on {
            start.elapsed().as_secs_f64()
        } else {
            0.0
        };

        let _ = cr.save();
        cr.translate((width as f64 - size) / 2.0, (height as f64 - size) / 2.0);
        cr.scale(size / 128.0, size / 128.0);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_join(LineJoin::Round);

        match art {
            SlideArt::WelcomeHero => draw_welcome_hero(cr, t, animations_on),
            SlideArt::InfraredSensor => draw_ir_sensor(cr, t, animations_on),
            SlideArt::ManageFaces => draw_manage_faces(cr, t, animations_on),
            SlideArt::ReadyCheck => draw_ready_check(cr, t, animations_on),
        }

        let _ = cr.restore();
    });

    area
}

fn rounded_rect(cr: &Context, x: f64, y: f64, w: f64, h: f64, r: f64) {
    cr.new_path();
    cr.arc(x + w - r, y + r, r, -PI / 2.0, 0.0);
    cr.arc(x + w - r, y + h - r, r, 0.0, PI / 2.0);
    cr.arc(x + r, y + h - r, r, PI / 2.0, PI);
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    cr.close_path();
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn ease_out_cubic(t: f64) -> f64 {
    let x = t.clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

/// Slide 1: Our Adwaita 2.5D Face ID hero icon gently floating with breathing
/// brackets, natural eye blink, and gliding IR green sweep.
fn draw_welcome_hero(cr: &Context, t: f64, animated: bool) {
    let float_y = if animated { (t * 2.0).sin() * 2.5 } else { 0.0 };
    let _ = cr.save();
    cr.translate(0.0, float_y);

    // Bottom 2.5D Adwaita lip (GNOME Blue 5 -> Blue 4 -> Blue 5)
    let lip = LinearGradient::new(12.0, 0.0, 116.0, 0.0);
    lip.add_color_stop_rgb(0.0, 0.075, 0.275, 0.525);
    lip.add_color_stop_rgb(0.5, 0.110, 0.443, 0.847);
    lip.add_color_stop_rgb(1.0, 0.075, 0.275, 0.525);
    rounded_rect(cr, 14.0, 18.0, 100.0, 96.0, 22.0);
    let _ = cr.set_source(&lip);
    let _ = cr.fill();

    // Main top tile (GNOME Blue 3 -> Blue 4)
    let top = LinearGradient::new(0.0, 12.0, 0.0, 108.0);
    top.add_color_stop_rgb(0.0, 0.208, 0.518, 0.894);
    top.add_color_stop_rgb(1.0, 0.110, 0.443, 0.847);
    rounded_rect(cr, 14.0, 12.0, 100.0, 96.0, 22.0);
    let _ = cr.set_source(&top);
    let _ = cr.fill();

    // Recessed sensor glass
    rounded_rect(cr, 24.0, 22.0, 80.0, 76.0, 14.0);
    cr.set_source_rgba(0.102, 0.373, 0.706, 0.36);
    let _ = cr.fill();

    // Gliding green IR scan sweep clipped inside sensor glass
    let _ = cr.save();
    rounded_rect(cr, 24.0, 22.0, 80.0, 76.0, 14.0);
    cr.clip();
    let sweep = if animated {
        ((t * 2.2 - PI / 2.0).sin() + 1.0) / 2.0
    } else {
        0.52
    };
    let scan_y = lerp(30.0, 88.0, sweep);
    let grad = LinearGradient::new(0.0, scan_y - 20.0, 0.0, scan_y + 2.0);
    grad.add_color_stop_rgba(0.0, 0.561, 0.941, 0.643, 0.0);
    grad.add_color_stop_rgba(1.0, 0.341, 0.890, 0.537, 0.35);
    let _ = cr.set_source(&grad);
    cr.rectangle(24.0, scan_y - 20.0, 80.0, 22.0);
    let _ = cr.fill();
    cr.set_source_rgba(0.561, 0.941, 0.643, 0.9);
    cr.rectangle(24.0, scan_y, 80.0, 2.8);
    let _ = cr.fill();
    let _ = cr.restore();

    // Breathing brackets + blinking face
    let breathe = if animated {
        1.0 + 0.025 * (t * 2.8).sin()
    } else {
        1.0
    };
    let eye_h = if animated {
        let cyc = t % 2.8;
        if cyc > 2.62 {
            let p = (cyc - 2.62) / 0.18;
            4.5 * (p * PI).cos().abs().max(0.15)
        } else {
            4.5
        }
    } else {
        4.5
    };

    let _ = cr.save();
    cr.translate(64.0, 60.0);
    cr.scale(breathe, breathe);
    cr.translate(-64.0, -60.0);
    draw_brackets(cr, 34.0, 30.0, 60.0, 60.0, 10.0, 14.0, 5.5, (1.0, 1.0, 1.0, 0.98));
    let _ = cr.restore();

    // Face features
    cr.set_source_rgba(1.0, 1.0, 1.0, 0.98);
    cr.set_line_width(5.2);
    cr.move_to(50.0, 51.0 - eye_h);
    cr.line_to(50.0, 51.0 + eye_h);
    let _ = cr.stroke();
    cr.move_to(78.0, 51.0 - eye_h);
    cr.line_to(78.0, 51.0 + eye_h);
    let _ = cr.stroke();
    cr.move_to(64.0, 47.0);
    cr.line_to(64.0, 61.0);
    cr.curve_to(64.0, 63.5, 62.5, 64.5, 59.8, 64.5);
    let _ = cr.stroke();
    cr.move_to(50.0, 73.0);
    cr.curve_to(57.0, 82.0, 71.0, 82.0, 78.0, 73.0);
    let _ = cr.stroke();

    let _ = cr.restore();
}

/// Slide 2: Sleek IR camera bar projecting soft infrared waves onto a local
/// geometric face silhouette (with a subtle shield/lock badge for privacy).
fn draw_ir_sensor(cr: &Context, t: f64, animated: bool) {
    // Soft circular background backdrop (GNOME Blue 1 translucent)
    cr.set_source_rgba(0.208, 0.518, 0.894, 0.14);
    cr.arc(64.0, 66.0, 52.0, 0.0, 2.0 * PI);
    let _ = cr.fill();

    // Top IR camera bar (GNOME Dark 3)
    rounded_rect(cr, 30.0, 14.0, 68.0, 16.0, 8.0);
    cr.set_source_rgb(0.239, 0.220, 0.275);
    let _ = cr.fill();

    // Camera lens + pulsing IR emitter LEDs (GNOME Red 1 + Blue 2)
    cr.set_source_rgb(0.384, 0.627, 0.918);
    cr.arc(64.0, 22.0, 4.2, 0.0, 2.0 * PI);
    let _ = cr.fill();

    let led_pulse = if animated {
        0.55 + 0.45 * (t * 4.5).sin()
    } else {
        0.85
    };
    cr.set_source_rgba(0.965, 0.380, 0.318, led_pulse);
    cr.arc(46.0, 22.0, 2.6, 0.0, 2.0 * PI);
    let _ = cr.fill();
    cr.arc(82.0, 22.0, 2.6, 0.0, 2.0 * PI);
    let _ = cr.fill();

    // Translucent IR projection cone
    let cone = LinearGradient::new(0.0, 30.0, 0.0, 108.0);
    cone.add_color_stop_rgba(0.0, 0.600, 0.757, 0.945, 0.34);
    cone.add_color_stop_rgba(1.0, 0.341, 0.890, 0.537, 0.04);
    cr.move_to(46.0, 30.0);
    cr.line_to(82.0, 30.0);
    cr.line_to(104.0, 104.0);
    cr.line_to(24.0, 104.0);
    cr.close_path();
    let _ = cr.set_source(&cone);
    let _ = cr.fill();

    // Expanding IR wave arcs radiating from sensor
    for i in 0..3 {
        let phase = if animated {
            (t * 0.75 + i as f64 / 3.0).fract()
        } else {
            (i as f64 + 1.0) / 4.0
        };
        let r = lerp(12.0, 56.0, phase);
        let alpha = (1.0 - phase) * 0.45;
        cr.set_source_rgba(0.384, 0.627, 0.918, alpha);
        cr.set_line_width(2.2);
        cr.arc(64.0, 30.0, r, 0.28 * PI, 0.72 * PI);
        let _ = cr.stroke();
    }

    // Centered face badge inside the beam
    rounded_rect(cr, 40.0, 54.0, 48.0, 52.0, 14.0);
    cr.set_source_rgb(0.208, 0.518, 0.894);
    let _ = cr.fill();

    // Stylized face + animated scan sweep
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.set_line_width(3.6);
    cr.move_to(54.0, 69.0);
    cr.line_to(54.0, 75.0);
    let _ = cr.stroke();
    cr.move_to(74.0, 69.0);
    cr.line_to(74.0, 75.0);
    let _ = cr.stroke();
    cr.move_to(54.0, 88.0);
    cr.curve_to(60.0, 94.0, 68.0, 94.0, 74.0, 88.0);
    let _ = cr.stroke();

    // Local privacy badge (GNOME Green 4 circle + white lock checkmark)
    cr.set_source_rgb(0.180, 0.761, 0.494);
    cr.arc(90.0, 98.0, 13.0, 0.0, 2.0 * PI);
    let _ = cr.fill();
    cr.set_source_rgb(1.0, 1.0, 1.0);
    cr.set_line_width(3.0);
    cr.move_to(84.5, 98.0);
    cr.line_to(88.5, 102.0);
    cr.line_to(96.0, 93.5);
    let _ = cr.stroke();
}

/// Slide 3: Floating stack of Adwaita face profile cards (showing named faces
/// up to 5 with gentle staggered levitation).
fn draw_manage_faces(cr: &Context, t: f64, animated: bool) {
    // Soft backdrop circle
    cr.set_source_rgba(0.569, 0.255, 0.675, 0.12);
    cr.arc(64.0, 64.0, 52.0, 0.0, 2.0 * PI);
    let _ = cr.fill();

    let cards: [(f64, (f64, f64, f64), f64); 3] = [
        (22.0, (0.569, 0.255, 0.675), 0.0), // Purple 3
        (52.0, (0.208, 0.518, 0.894), 1.4), // Blue 3
        (82.0, (0.180, 0.761, 0.494), 2.8), // Green 4
    ];

    for (i, (base_y, accent, phase)) in cards.iter().enumerate() {
        let bob = if animated {
            (t * 2.1 + phase).sin() * 2.0
        } else {
            0.0
        };
        let y = base_y + bob;

        // Card drop shadow
        rounded_rect(cr, 18.0, y + 2.5, 92.0, 24.0, 9.0);
        cr.set_source_rgba(0.0, 0.0, 0.0, 0.16);
        let _ = cr.fill();

        // Card body
        rounded_rect(cr, 18.0, y, 92.0, 24.0, 9.0);
        cr.set_source_rgb(0.965, 0.961, 0.957);
        let _ = cr.fill();

        // Avatar pill circle
        cr.set_source_rgb(accent.0, accent.1, accent.2);
        cr.arc(32.0, y + 12.0, 7.2, 0.0, 2.0 * PI);
        let _ = cr.fill();

        // Tiny white face dot + smile inside avatar
        cr.set_source_rgb(1.0, 1.0, 1.0);
        cr.arc(32.0, y + 10.2, 2.3, 0.0, 2.0 * PI);
        let _ = cr.fill();
        cr.set_line_width(1.6);
        cr.arc(32.0, y + 17.5, 4.0, 1.2 * PI, 1.8 * PI);
        let _ = cr.stroke();

        // Title & subtitle skeleton bars
        rounded_rect(cr, 45.0, y + 6.5, 36.0 - (i as f64 * 4.0), 4.5, 2.2);
        cr.set_source_rgba(0.239, 0.220, 0.275, 0.75);
        let _ = cr.fill();

        rounded_rect(cr, 45.0, y + 14.0, 24.0, 3.2, 1.6);
        cr.set_source_rgba(0.369, 0.361, 0.392, 0.38);
        let _ = cr.fill();

        // Right-side status indicator dot
        cr.set_source_rgba(accent.0, accent.1, accent.2, 0.85);
        cr.arc(98.0, y + 12.0, 3.2, 0.0, 2.0 * PI);
        let _ = cr.fill();
    }
}

/// Slide 4: Face ID morphing into a celebratory green checkmark loop, matching
/// the GNOME Shell lock-screen animation for visual cohesion.
fn draw_ready_check(cr: &Context, t: f64, animated: bool) {
    // 3.4s smooth loop: 0..1.1 morph to check, 1.1..2.6 hold check, 2.6..3.4 morph back
    let p = if animated {
        let cyc = t % 3.4;
        if cyc < 0.9 {
            ease_out_cubic(cyc / 0.9)
        } else if cyc < 2.6 {
            1.0
        } else {
            1.0 - ease_out_cubic((cyc - 2.6) / 0.8)
        }
    } else {
        1.0
    };

    // Soft circular glow backdrop
    let bg_r = lerp(0.208, 0.180, p);
    let bg_g = lerp(0.518, 0.761, p);
    let bg_b = lerp(0.894, 0.494, p);
    cr.set_source_rgba(bg_r, bg_g, bg_b, 0.15);
    cr.arc(64.0, 64.0, 50.0, 0.0, 2.0 * PI);
    let _ = cr.fill();

    // Expanding subtle ripple right after check completes
    if animated {
        let cyc = t % 3.4;
        if (0.7..1.8).contains(&cyc) {
            let rp = (cyc - 0.7) / 1.1;
            cr.set_source_rgba(0.341, 0.890, 0.537, (1.0 - rp) * 0.40);
            cr.set_line_width(2.5);
            cr.arc(64.0, 64.0, lerp(36.0, 55.0, ease_out_cubic(rp)), 0.0, 2.0 * PI);
            let _ = cr.stroke();
        }
    }

    let stroke_r = lerp(0.208, 0.180, p);
    let stroke_g = lerp(0.518, 0.761, p);
    let stroke_b = lerp(0.894, 0.494, p);

    // Outer brackets morphing into a full circle
    let r = lerp(12.0, 36.0, p);
    let arm = lerp(18.0, 36.0, p);
    draw_brackets(
        cr,
        28.0,
        28.0,
        72.0,
        72.0,
        r,
        arm,
        6.5,
        (stroke_r, stroke_g, stroke_b, 1.0),
    );

    // Face fading out as p goes 0 -> 0.45
    if p < 0.45 {
        let fa = 1.0 - ease_out_cubic(p / 0.45);
        cr.set_source_rgba(stroke_r, stroke_g, stroke_b, fa);
        cr.set_line_width(5.2);
        cr.move_to(51.0, 50.0);
        cr.line_to(51.0, 59.0);
        let _ = cr.stroke();
        cr.move_to(77.0, 50.0);
        cr.line_to(77.0, 59.0);
        let _ = cr.stroke();
        cr.move_to(51.0, 74.0);
        cr.curve_to(58.0, 82.0, 70.0, 82.0, 77.0, 74.0);
        let _ = cr.stroke();
    }

    // Checkmark drawing in as p goes 0.35 -> 1.0
    if p > 0.35 {
        let cp = ease_out_cubic((p - 0.35) / 0.65);
        cr.set_source_rgba(0.180, 0.761, 0.494, 1.0);
        cr.set_line_width(7.0);
        let (x0, y0) = (46.0, 65.0);
        let (x1, y1) = (59.0, 78.0);
        let (x2, y2) = (84.0, 51.0);
        let split = 0.36;
        cr.move_to(x0, y0);
        if cp <= split {
            let s = cp / split;
            cr.line_to(lerp(x0, x1, s), lerp(y0, y1, s));
        } else {
            let s = (cp - split) / (1.0 - split);
            cr.line_to(x1, y1);
            cr.line_to(lerp(x1, x2, s), lerp(y1, y2, s));
        }
        let _ = cr.stroke();
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_brackets(
    cr: &Context,
    x: f64,
    y: f64,
    w: f64,
    h: f64,
    r: f64,
    arm: f64,
    line_width: f64,
    rgba: (f64, f64, f64, f64),
) {
    let x2 = x + w;
    let y2 = y + h;
    cr.set_source_rgba(rgba.0, rgba.1, rgba.2, rgba.3);
    cr.set_line_width(line_width);

    // Top-left
    cr.new_path();
    cr.move_to(x, y + arm);
    if arm > r {
        cr.line_to(x, y + r);
    }
    cr.arc(x + r, y + r, r, PI, 1.5 * PI);
    if arm > r {
        cr.line_to(x + arm, y);
    }
    let _ = cr.stroke();

    // Top-right
    cr.new_path();
    cr.move_to(x2 - arm, y);
    if arm > r {
        cr.line_to(x2 - r, y);
    }
    cr.arc(x2 - r, y + r, r, -PI / 2.0, 0.0);
    if arm > r {
        cr.line_to(x2, y + arm);
    }
    let _ = cr.stroke();

    // Bottom-right
    cr.new_path();
    cr.move_to(x2, y2 - arm);
    if arm > r {
        cr.line_to(x2, y2 - r);
    }
    cr.arc(x2 - r, y2 - r, r, 0.0, PI / 2.0);
    if arm > r {
        cr.line_to(x2 - arm, y2);
    }
    let _ = cr.stroke();

    // Bottom-left
    cr.new_path();
    cr.move_to(x + arm, y2);
    if arm > r {
        cr.line_to(x + r, y2);
    }
    cr.arc(x + r, y2 - r, r, PI / 2.0, PI);
    if arm > r {
        cr.line_to(x, y2 - arm);
    }
    let _ = cr.stroke();
}
