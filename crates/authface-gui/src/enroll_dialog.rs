use std::cell::{Cell, RefCell};
use std::f64::consts::PI;
use std::io::{BufRead, BufReader, Read};
use std::process::{Command, ExitStatus, Stdio};
use std::rc::Rc;
use std::time::{Duration, Instant};

use cairo::{Context, LineCap, LineJoin};
use face_auth_core::i18n::{EnrollDialogMessages, GuiMessages, Locale};
use gtk4::glib;
use gtk4::prelude::*;
use libadwaita::prelude::*;

const RING_SIZE: i32 = 188;
const TICK_COUNT: usize = 36;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Phase {
    Authorizing,
    Capturing,
    Success,
    Failed,
}

struct AnimState {
    phase: Phase,
    phase_start: Instant,
    started_at: Instant,
    /// Smoothly interpolated 0.0..=1.0 capture progress.
    display_progress: f64,
    /// Target 0.0..=1.0 capture progress from `captured N/M`.
    target_progress: f64,
    /// Timestamp of the last completed frame capture (drives green ripple).
    last_capture_at: Option<Instant>,
    /// Timestamp of the last no-face warning (drives gentle amber glow).
    last_warn_at: Option<Instant>,
}

enum StreamEvent {
    CapturingStarted,
    PositionWarning,
    Captured { done: usize, total: usize },
    Finished(Result<(ExitStatus, String), String>),
}

/// Present a live, Face ID–inspired animated enrollment dialog that streams
/// real-time progress from `pkexec face-enroll` and animates a 36-tick radial
/// progress ring + checkmark morph at 60 FPS.
#[allow(clippy::too_many_arguments)]
pub fn present_enroll_dialog<F>(
    parent: &libadwaita::ApplicationWindow,
    locale: Locale,
    ui: GuiMessages,
    alias_label: Option<&str>,
    is_improve: bool,
    total_frames: usize,
    args: Vec<String>,
    on_complete: F,
) where
    F: FnOnce(String) + 'static,
{
    let msg: EnrollDialogMessages = locale.enroll_dialog_messages();
    let now = Instant::now();

    let anim = Rc::new(RefCell::new(AnimState {
        phase: Phase::Authorizing,
        phase_start: now,
        started_at: now,
        display_progress: 0.0,
        target_progress: 0.0,
        last_capture_at: None,
        last_warn_at: None,
    }));

    let drawing_area = gtk4::DrawingArea::builder()
        .content_width(RING_SIZE)
        .content_height(RING_SIZE)
        .halign(gtk4::Align::Center)
        .valign(gtk4::Align::Center)
        .build();

    let anim_draw = Rc::clone(&anim);
    drawing_area.set_draw_func(move |_area, cr, w, h| {
        let size = (w.min(h) as f64).max(1.0);
        let animations_on = gtk4::Settings::default()
            .map(|s| s.is_gtk_enable_animations())
            .unwrap_or(true);
        let st = anim_draw.borrow();

        let _ = cr.save();
        cr.translate((w as f64 - size) / 2.0, (h as f64 - size) / 2.0);
        cr.scale(size / 128.0, size / 128.0);
        cr.set_line_cap(LineCap::Round);
        cr.set_line_join(LineJoin::Round);
        draw_enroll_ring(cr, &st, animations_on);
        let _ = cr.restore();
    });

    let heading_text = if is_improve {
        msg.title_improve
    } else {
        msg.title_enroll
    };

    let heading = gtk4::Label::builder()
        .label(heading_text)
        .justify(gtk4::Justification::Center)
        .wrap(true)
        .css_classes(vec!["title-2".to_string()])
        .build();

    let alias_badge = alias_label.map(|a| {
        gtk4::Label::builder()
            .label(a)
            .css_classes(vec!["caption-heading".to_string(), "dim-label".to_string()])
            .build()
    });

    let status_label = gtk4::Label::builder()
        .label(msg.authorizing)
        .justify(gtk4::Justification::Center)
        .wrap(true)
        .max_width_chars(36)
        .css_classes(vec!["body".to_string(), "dim-label".to_string()])
        .build();

    let counter_label = gtk4::Label::builder()
        .label(format!("0 / {total_frames}"))
        .css_classes(vec!["caption-heading".to_string(), "numeric".to_string()])
        .visible(false)
        .build();

    let close_button = gtk4::Button::builder()
        .label(msg.done_button)
        .use_underline(true)
        .halign(gtk4::Align::Center)
        .margin_top(12)
        .visible(false)
        .css_classes(vec!["suggested-action".to_string(), "pill".to_string()])
        .build();

    let content = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(10)
        .halign(gtk4::Align::Center)
        .valign(gtk4::Align::Center)
        .margin_top(28)
        .margin_bottom(28)
        .margin_start(32)
        .margin_end(32)
        .build();

    content.append(&drawing_area);
    content.append(&heading);
    if let Some(badge) = alias_badge {
        content.append(&badge);
    }
    content.append(&status_label);
    content.append(&counter_label);
    content.append(&close_button);

    let dialog = libadwaita::Dialog::builder()
        .content_width(400)
        .content_height(390)
        .can_close(false)
        .child(&content)
        .build();

    let running = Rc::new(Cell::new(true));
    let on_complete = Rc::new(RefCell::new(Some(on_complete)));
    let final_toast: Rc<RefCell<Option<String>>> = Rc::new(RefCell::new(None));

    let d_btn = dialog.clone();
    close_button.connect_clicked(move |_| {
        d_btn.close();
    });

    let running_close = Rc::clone(&running);
    let cb_close = Rc::clone(&on_complete);
    let toast_close = Rc::clone(&final_toast);
    dialog.connect_closed(move |_| {
        running_close.set(false);
        if let Some(cb) = cb_close.borrow_mut().take() {
            let text = toast_close.borrow_mut().take().unwrap_or_default();
            cb(text);
        }
    });

    // Smooth 60 FPS animation driver (active only while dialog is open).
    let anim_tick = Rc::clone(&anim);
    let area_tick = drawing_area.clone();
    let running_tick = Rc::clone(&running);
    glib::timeout_add_local(Duration::from_millis(16), move || {
        if !running_tick.get() {
            return glib::ControlFlow::Break;
        }
        {
            let mut st = anim_tick.borrow_mut();
            let diff = st.target_progress - st.display_progress;
            if diff.abs() > 0.001 {
                st.display_progress += diff * 0.16;
            } else {
                st.display_progress = st.target_progress;
            }
        }
        area_tick.queue_draw();
        glib::ControlFlow::Continue
    });

    // Spawn `pkexec face-enroll ...` and stream stdout line-by-line in real time.
    let (tx, rx) = async_channel::unbounded();
    std::thread::spawn(move || {
        let mut child = match Command::new("pkexec")
            .args(&args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
        {
            Ok(c) => c,
            Err(e) => {
                let _ = tx.send_blocking(StreamEvent::Finished(Err(format!("pkexec: {e}"))));
                return;
            }
        };

        let stderr_handle = child.stderr.take().map(|mut err| {
            std::thread::spawn(move || {
                let mut buf = String::new();
                let _ = err.read_to_string(&mut buf);
                buf
            })
        });

        let mut started = false;
        if let Some(stdout) = child.stdout.take() {
            let reader = BufReader::new(stdout);
            for line in reader.lines().map_while(Result::ok) {
                let trimmed = line.trim();
                if !started && !trimmed.is_empty() {
                    started = true;
                    let _ = tx.send_blocking(StreamEvent::CapturingStarted);
                }
                if let Some((done, total)) = parse_captured_line(trimmed) {
                    let _ = tx.send_blocking(StreamEvent::Captured { done, total });
                } else if trimmed.contains("no face detected") || trimmed.contains("nothing in frame") {
                    let _ = tx.send_blocking(StreamEvent::PositionWarning);
                }
            }
        }

        let status = child.wait();
        let stderr_text = stderr_handle
            .and_then(|h| h.join().ok())
            .unwrap_or_default();

        match status {
            Ok(st) => {
                let _ = tx.send_blocking(StreamEvent::Finished(Ok((st, stderr_text))));
            }
            Err(e) => {
                let _ = tx.send_blocking(StreamEvent::Finished(Err(format!("wait: {e}"))));
            }
        }
    });

    let anim_ev = Rc::clone(&anim);
    let area_ev = drawing_area.clone();
    let heading_ev = heading.clone();
    let status_ev = status_label.clone();
    let counter_ev = counter_label.clone();
    let close_ev = close_button.clone();
    let dialog_ev = dialog.clone();
    let toast_ev = Rc::clone(&final_toast);

    glib::spawn_future_local(async move {
        while let Ok(event) = rx.recv().await {
            match event {
                StreamEvent::CapturingStarted => {
                    let mut st = anim_ev.borrow_mut();
                    st.phase = Phase::Capturing;
                    st.phase_start = Instant::now();
                    status_ev.set_text(msg.look_at_camera);
                    counter_ev.set_visible(true);
                    area_ev.queue_draw();
                }
                StreamEvent::PositionWarning => {
                    anim_ev.borrow_mut().last_warn_at = Some(Instant::now());
                    status_ev.set_text(msg.position_face);
                    area_ev.queue_draw();
                }
                StreamEvent::Captured { done, total } => {
                    {
                        let mut st = anim_ev.borrow_mut();
                        st.phase = Phase::Capturing;
                        st.target_progress = (done as f64 / total.max(1) as f64).clamp(0.0, 1.0);
                        st.last_capture_at = Some(Instant::now());
                        st.last_warn_at = None;
                    }
                    counter_ev.set_visible(true);
                    counter_ev.set_text(&format!("{done} / {total}"));
                    status_ev.set_text(msg.capturing_progress);
                    area_ev.queue_draw();
                }
                StreamEvent::Finished(res) => {
                    dialog_ev.set_can_close(true);
                    let (ok, message) = match res {
                        Ok((status, stderr)) => {
                            let code = status.code().unwrap_or(-1);
                            match code {
                                0 => (
                                    true,
                                    if is_improve {
                                        ui.toast_improved.to_string()
                                    } else {
                                        ui.toast_enrolled.to_string()
                                    },
                                ),
                                126 => (false, ui.toast_cancelled.to_string()),
                                127 => (false, ui.toast_helper_missing.to_string()),
                                _ => {
                                    let detail = stderr.lines().last().unwrap_or("").trim();
                                    let text = if detail.is_empty() {
                                        format!("Failed (exit {code})")
                                    } else {
                                        detail.to_string()
                                    };
                                    (false, text)
                                }
                            }
                        }
                        Err(e) => (false, e),
                    };

                    *toast_ev.borrow_mut() = Some(message.clone());

                    if ok {
                        {
                            let mut st = anim_ev.borrow_mut();
                            st.phase = Phase::Success;
                            st.phase_start = Instant::now();
                            st.target_progress = 1.0;
                            st.display_progress = 1.0;
                        }
                        heading_ev.set_text(if is_improve {
                            msg.done_improve
                        } else {
                            msg.done_enroll
                        });
                        status_ev.set_text(&message);
                        counter_ev.set_visible(false);
                        close_ev.set_label(msg.done_button);
                        close_ev.set_visible(true);
                        area_ev.queue_draw();

                        // Let the user savor the green checkmark morph, then auto-close cleanly.
                        let d_auto = dialog_ev.clone();
                        glib::timeout_add_local_once(Duration::from_millis(1350), move || {
                            d_auto.close();
                        });
                    } else {
                        {
                            let mut st = anim_ev.borrow_mut();
                            st.phase = Phase::Failed;
                            st.phase_start = Instant::now();
                        }
                        heading_ev.set_text(msg.failed_title);
                        status_ev.set_text(&message);
                        counter_ev.set_visible(false);
                        close_ev.remove_css_class("suggested-action");
                        close_ev.set_label(msg.close);
                        close_ev.set_visible(true);
                        area_ev.queue_draw();
                    }
                    break;
                }
            }
        }
    });

    dialog.present(Some(parent));
}

fn parse_captured_line(line: &str) -> Option<(usize, usize)> {
    let rest = line.strip_prefix("captured ")?;
    let (done, total) = rest.split_once('/')?;
    Some((done.trim().parse().ok()?, total.trim().parse().ok()?))
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

fn ease_out_cubic(t: f64) -> f64 {
    let x = t.clamp(0.0, 1.0);
    1.0 - (1.0 - x).powi(3)
}

fn draw_enroll_ring(cr: &Context, st: &AnimState, animated: bool) {
    let t = if animated {
        st.started_at.elapsed().as_secs_f64()
    } else {
        0.0
    };
    let phase_t = if animated {
        st.phase_start.elapsed().as_secs_f64()
    } else {
        1.0
    };

    // Subtle horizontal damped shake on failure.
    let shake_x = if st.phase == Phase::Failed && animated {
        let p = (phase_t / 0.52).clamp(0.0, 1.0);
        (p * PI * 5.0).sin() * (1.0 - p).powf(1.2) * 5.5
    } else {
        0.0
    };

    let _ = cr.save();
    cr.translate(shake_x, 0.0);

    // 1. Celebratory expanding ripple on each capture or on final success.
    if animated {
        if let Some(cap_at) = st.last_capture_at {
            let dt = cap_at.elapsed().as_secs_f64();
            if dt < 0.65 {
                let rp = ease_out_cubic(dt / 0.65);
                cr.set_source_rgba(0.341, 0.890, 0.537, (1.0 - rp) * 0.35);
                cr.set_line_width(2.2);
                cr.arc(64.0, 64.0, lerp(44.0, 61.0, rp), 0.0, 2.0 * PI);
                let _ = cr.stroke();
            }
        }
        if st.phase == Phase::Success && phase_t < 0.9 {
            let rp = ease_out_cubic(phase_t / 0.9);
            cr.set_source_rgba(0.341, 0.890, 0.537, (1.0 - rp) * 0.45);
            cr.set_line_width(2.8);
            cr.arc(64.0, 64.0, lerp(46.0, 62.0, rp), 0.0, 2.0 * PI);
            let _ = cr.stroke();
        }
    }

    // 2. Soft inner glow backdrop
    let (bg_r, bg_g, bg_b, bg_a) = match st.phase {
        Phase::Authorizing => (0.208, 0.518, 0.894, 0.12),
        Phase::Capturing => (0.208, 0.518, 0.894, 0.15),
        Phase::Success => (0.180, 0.761, 0.494, 0.18),
        Phase::Failed => (0.965, 0.380, 0.318, 0.16),
    };
    cr.set_source_rgba(bg_r, bg_g, bg_b, bg_a);
    cr.arc(64.0, 64.0, 38.0, 0.0, 2.0 * PI);
    let _ = cr.fill();

    // 3. 36 Apple Face ID–style radial tick bars around the circle
    let warn_strength = st
        .last_warn_at
        .map(|w| (1.0 - w.elapsed().as_secs_f64() / 0.7).clamp(0.0, 1.0))
        .unwrap_or(0.0);

    let lit_ticks = st.display_progress * TICK_COUNT as f64;
    let orbit_pos = (t * 14.0) % TICK_COUNT as f64;

    for i in 0..TICK_COUNT {
        let angle = -PI / 2.0 + (i as f64 / TICK_COUNT as f64) * 2.0 * PI;
        let cos_a = angle.cos();
        let sin_a = angle.sin();

        let (r_in, r_out, width, rgba) = match st.phase {
            Phase::Authorizing => {
                // Smooth orbiting GNOME Blue comet around the ring while awaiting pkexec.
                let mut dist = (orbit_pos - i as f64).rem_euclid(TICK_COUNT as f64);
                if dist > TICK_COUNT as f64 / 2.0 {
                    dist = TICK_COUNT as f64 - dist;
                }
                let glow = (1.0 - dist / 6.5).clamp(0.0, 1.0);
                (
                    45.0,
                    lerp(51.5, 55.0, glow),
                    lerp(2.4, 3.2, glow),
                    (0.384, 0.627, 0.918, lerp(0.20, 0.95, glow)),
                )
            }
            Phase::Capturing => {
                let tick_fill = (lit_ticks - i as f64).clamp(0.0, 1.0);
                if tick_fill > 0.0 {
                    // Lit progress ticks pop outward slightly in vibrant GNOME Green 2!
                    let pop = if tick_fill < 1.0 {
                        (tick_fill * PI).sin() * 2.5
                    } else {
                        0.0
                    };
                    (
                        44.5,
                        lerp(51.5, 55.5, tick_fill) + pop,
                        lerp(2.4, 3.3, tick_fill),
                        (
                            lerp(0.384, 0.341, tick_fill),
                            lerp(0.627, 0.890, tick_fill),
                            lerp(0.918, 0.537, tick_fill),
                            lerp(0.35, 1.0, tick_fill),
                        ),
                    )
                } else {
                    // Unfilled ticks gently pulse amber if no face is centered, else calm slate-blue.
                    let r = lerp(0.55, 1.0, warn_strength);
                    let g = lerp(0.60, 0.64, warn_strength);
                    let b = lerp(0.68, 0.28, warn_strength);
                    let a = lerp(0.24, 0.65, warn_strength);
                    (45.5, 51.5, 2.4, (r, g, b, a))
                }
            }
            Phase::Success => {
                let pop = if phase_t < 0.45 {
                    (phase_t / 0.45 * PI).sin() * 2.4
                } else {
                    0.0
                };
                (44.5, 55.5 + pop, 3.3, (0.341, 0.890, 0.537, 1.0))
            }
            Phase::Failed => {
                let blink = if animated {
                    0.65 + 0.35 * (phase_t * 18.0).sin().abs() * (1.0 - (phase_t / 0.6).clamp(0.0, 1.0))
                } else {
                    1.0
                };
                (45.0, 53.5, 3.0, (0.965, 0.380, 0.318, blink))
            }
        };

        cr.set_source_rgba(rgba.0, rgba.1, rgba.2, rgba.3);
        cr.set_line_width(width);
        cr.move_to(64.0 + cos_a * r_in, 64.0 + sin_a * r_in);
        cr.line_to(64.0 + cos_a * r_out, 64.0 + sin_a * r_out);
        let _ = cr.stroke();
    }

    // 4. Center Face ID glyph / Checkmark morph
    match st.phase {
        Phase::Authorizing | Phase::Capturing => {
            let look_x = if animated && st.phase == Phase::Capturing {
                (t * 2.2).sin() * 2.2
            } else {
                0.0
            };
            let look_y = if animated && st.phase == Phase::Capturing {
                (t * 1.5 + 0.6).sin() * 1.2
            } else {
                0.0
            };
            let eye_h = if animated {
                let cyc = t % 2.6;
                if cyc > 2.42 {
                    let bp = (cyc - 2.42) / 0.18;
                    3.6 * (bp * PI).cos().abs().max(0.15)
                } else {
                    3.6
                }
            } else {
                3.6
            };

            let _ = cr.save();
            cr.translate(look_x, look_y);
            draw_center_face(cr, (0.384, 0.627, 0.918, 0.96), eye_h, 1.0);
            let _ = cr.restore();
        }
        Phase::Success => {
            let cp = ease_out_cubic((phase_t / 0.42).clamp(0.0, 1.0));
            let pop = if phase_t < 0.45 {
                1.0 + 0.08 * (phase_t / 0.45 * PI).sin()
            } else {
                1.0
            };
            let _ = cr.save();
            cr.translate(64.0, 64.0);
            cr.scale(pop, pop);
            cr.translate(-64.0, -64.0);

            cr.set_source_rgba(0.341, 0.890, 0.537, 1.0);
            cr.set_line_width(6.2);
            let (x0, y0) = (48.0, 65.0);
            let (x1, y1) = (59.5, 76.5);
            let (x2, y2) = (81.5, 52.5);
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
            let _ = cr.restore();
        }
        Phase::Failed => {
            draw_center_face(cr, (0.965, 0.380, 0.318, 0.98), 3.6, -0.35);
        }
    }

    let _ = cr.restore();
}

fn draw_center_face(cr: &Context, rgba: (f64, f64, f64, f64), eye_h: f64, smile_mood: f64) {
    cr.set_source_rgba(rgba.0, rgba.1, rgba.2, rgba.3);
    cr.set_line_width(4.2);

    // Eyes
    cr.move_to(53.0, 56.0 - eye_h);
    cr.line_to(53.0, 56.0 + eye_h);
    let _ = cr.stroke();
    cr.move_to(75.0, 56.0 - eye_h);
    cr.line_to(75.0, 56.0 + eye_h);
    let _ = cr.stroke();

    // Minimalist Face ID nose
    cr.move_to(64.0, 53.0);
    cr.line_to(64.0, 64.5);
    cr.curve_to(64.0, 66.8, 62.8, 67.6, 60.5, 67.6);
    let _ = cr.stroke();

    // Mouth
    let mouth_y = 75.0;
    let delta = 7.2 * smile_mood;
    cr.move_to(53.0, mouth_y);
    cr.curve_to(58.5, mouth_y + delta, 69.5, mouth_y + delta, 75.0, mouth_y);
    let _ = cr.stroke();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_face_enroll_capture_progress() {
        assert_eq!(parse_captured_line("captured 1/5"), Some((1, 5)));
        assert_eq!(parse_captured_line("captured 5/5"), Some((5, 5)));
        assert_eq!(parse_captured_line("no face detected, retrying..."), None);
    }
}
