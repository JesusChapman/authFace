use std::cell::{Cell, RefCell};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use face_auth_core::i18n::{GuiMessages, Locale};
use face_auth_core::storage::{
    load_metadata, validate_alias, FaceProfileMeta, DEFAULT_METADATA_DIR,
};
use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use libadwaita::prelude::*;

mod enroll_dialog;
mod preview;
mod welcome;
use preview::{CaptureController, PreviewEvent};

const APP_ID: &str = "dev.jesuschapman.authface";
const ENROLL_FRAMES: usize = 5;

// Absolute paths: pkexec resolves a bare name against the *caller's* PATH.
// RPM builds override FACE_AUTH_BIN_DIR to /usr/bin; deploy.sh uses /usr/local/bin.
const FACE_BIN_DIR: &str = match option_env!("FACE_AUTH_BIN_DIR") {
    Some(dir) => dir,
    None => "/usr/local/bin",
};

fn helper_bin(name: &str) -> String {
    format!("{FACE_BIN_DIR}/{name}")
}

const APP_CSS: &str = "
.camera-preview-card {
    border-radius: 12px;
    background-color: #121212;
}
.camera-status-pill {
    padding: 6px 14px;
    border-radius: 9999px;
}
";

struct GuiState {
    window: libadwaita::ApplicationWindow,
    controller: RefCell<CaptureController>,
    picture: gtk4::Picture,
    status_icon: gtk4::Image,
    status_label: gtk4::Label,
    camera_paths: Vec<String>,
    threshold_label: gtk4::Label,
    config_path: PathBuf,
    toast_overlay: libadwaita::ToastOverlay,
    faces_group: libadwaita::PreferencesGroup,
    face_rows: RefCell<Vec<gtk4::Widget>>,
    faces: RefCell<Vec<FaceProfileMeta>>,
    add_button: gtk4::Button,
    test_button: gtk4::Button,
    busy: Cell<bool>,
    username: String,
    max_faces: usize,
    locale: Locale,
    ui: GuiMessages,
}

fn main() -> glib::ExitCode {
    let app = libadwaita::Application::builder()
        .application_id(APP_ID)
        .build();

    app.connect_startup(|_| load_css());
    app.connect_activate(build_ui);
    app.run()
}

fn load_css() {
    let provider = gtk4::CssProvider::new();
    provider.load_from_string(APP_CSS);
    if let Some(display) = gdk::Display::default() {
        gtk4::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

fn build_ui(app: &libadwaita::Application) {
    let locale = Locale::detect();
    let ui = locale.gui_messages();

    let config = face_auth_core::FaceAuthConfig::load().unwrap_or_default();
    let config_path = config_path();
    let system_floor = system_threshold_floor();
    let max_faces = system_max_faces() as usize;

    // Resolve the invoking desktop user (handles `sudo authface-gui` safely).
    let username = match face_auth_core::user::invoking() {
        Ok(info) => info.name,
        Err(e) => {
            eprintln!("cannot determine which user to enrol: {e}");
            String::new()
        }
    };

    // ---- Header bar & primary menu ----
    let title_widget = libadwaita::WindowTitle::new(ui.app_title, ui.app_subtitle);

    let menu = gio::Menu::new();
    let actions_section = gio::Menu::new();
    actions_section.append(Some(ui.menu_test_auth), Some("win.test-auth"));
    menu.append_section(None, &actions_section);

    let app_section = gio::Menu::new();
    app_section.append(Some(ui.menu_welcome_tour), Some("win.welcome-tour"));
    app_section.append(Some(ui.menu_about), Some("win.about"));
    app_section.append(Some(ui.menu_quit), Some("app.quit"));
    menu.append_section(None, &app_section);

    let menu_button = gtk4::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .tooltip_text(ui.main_menu_tooltip)
        .menu_model(&menu)
        .primary(true)
        .build();

    let header = libadwaita::HeaderBar::builder()
        .centering_policy(libadwaita::CenteringPolicy::Strict)
        .title_widget(&title_widget)
        .build();
    header.pack_end(&menu_button);

    // ---- Live IR Camera Preview Card ----
    let picture = gtk4::Picture::builder()
        .halign(gtk4::Align::Fill)
        .valign(gtk4::Align::Fill)
        .hexpand(true)
        .vexpand(true)
        .content_fit(gtk4::ContentFit::Contain)
        .build();

    let status_icon = gtk4::Image::builder()
        .icon_name("camera-photo-symbolic")
        .pixel_size(16)
        .build();
    let status_label = gtk4::Label::builder()
        .label(ui.preview_starting)
        .css_classes(vec!["caption-heading".to_string()])
        .ellipsize(gtk4::pango::EllipsizeMode::End)
        .build();

    let status_pill = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(6)
        .halign(gtk4::Align::Center)
        .valign(gtk4::Align::End)
        .margin_bottom(12)
        .margin_start(12)
        .margin_end(12)
        .css_classes(vec!["osd".to_string(), "camera-status-pill".to_string()])
        .build();
    status_pill.append(&status_icon);
    status_pill.append(&status_label);

    let preview_overlay = gtk4::Overlay::builder()
        .child(&picture)
        .hexpand(true)
        .vexpand(true)
        .build();
    preview_overlay.add_overlay(&status_pill);

    let preview_card = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .height_request(240)
        .overflow(gtk4::Overflow::Hidden)
        .css_classes(vec!["card".to_string(), "camera-preview-card".to_string()])
        .build();
    preview_card.append(&preview_overlay);

    let preview_group = libadwaita::PreferencesGroup::new();
    preview_group.add(&preview_card);

    // ---- Enrolled Faces Group ----
    let add_button_content = libadwaita::ButtonContent::builder()
        .icon_name("list-add-symbolic")
        .label(ui.add_face_button)
        .use_underline(true)
        .build();
    let add_button = gtk4::Button::builder()
        .child(&add_button_content)
        .css_classes(vec!["flat".to_string()])
        .tooltip_text(ui.add_face_tooltip)
        .valign(gtk4::Align::Center)
        .build();

    let faces_group = libadwaita::PreferencesGroup::builder()
        .title(ui.faces_group_title)
        .header_suffix(&add_button)
        .build();

    // ---- Camera & Recognition Settings Group ----
    let account_icon_name = if username.is_empty() || username == "root" {
        "dialog-warning-symbolic"
    } else {
        "avatar-default-symbolic"
    };
    let account_subtitle = if username.is_empty() {
        ui.account_unknown.to_string()
    } else if username == "root" {
        format!("{username} — {}", ui.account_root_warning)
    } else {
        format!("{username} — {}", ui.account_active_subtitle)
    };
    let account_row = libadwaita::ActionRow::builder()
        .title(ui.account_row_title)
        .subtitle(&account_subtitle)
        .build();
    account_row.add_prefix(&gtk4::Image::from_icon_name(account_icon_name));

    let cameras = face_auth_core::capture::enumerate_ir_cameras();
    let (camera_display, camera_paths): (Vec<String>, Vec<String>) = if cameras.is_empty() {
        (vec![ui.no_ir_camera.to_string()], vec![config.device()])
    } else {
        cameras
            .iter()
            .map(|(path, name)| (format!("{path} ({name})"), path.clone()))
            .unzip()
    };
    let camera_refs: Vec<&str> = camera_display.iter().map(String::as_str).collect();
    let camera_store = gtk4::StringList::new(&camera_refs);
    let current_device = config.device();
    let device_index = camera_paths
        .iter()
        .position(|d| *d == current_device)
        .unwrap_or(0);

    let device_row = libadwaita::ComboRow::builder()
        .title(ui.camera_row_title)
        .subtitle(ui.camera_row_subtitle)
        .model(&camera_store)
        .selected(device_index as u32)
        .build();
    device_row.add_prefix(&gtk4::Image::from_icon_name("camera-photo-symbolic"));

    let initial_threshold = config.threshold().max(system_floor);
    let threshold_adj = gtk4::Adjustment::builder()
        .lower(system_floor as f64)
        .upper(0.95)
        .step_increment(0.01)
        .page_increment(0.1)
        .value(initial_threshold as f64)
        .build();

    let threshold_label = gtk4::Label::builder()
        .label(format!("{initial_threshold:.2}"))
        .width_chars(4)
        .css_classes(vec!["numeric".to_string(), "dim-label".to_string()])
        .build();

    let scale = gtk4::Scale::builder()
        .adjustment(&threshold_adj)
        .width_request(140)
        .hexpand(true)
        .draw_value(false)
        .valign(gtk4::Align::Center)
        .build();

    let threshold_box = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(12)
        .valign(gtk4::Align::Center)
        .build();
    threshold_box.append(&scale);
    threshold_box.append(&threshold_label);

    let threshold_row = libadwaita::ActionRow::builder()
        .title(ui.threshold_row_title)
        .subtitle(format!(
            "{}: {system_floor:.2} ({})",
            ui.threshold_hint_prefix,
            face_auth_core::config::SYSTEM_CONFIG_PATH
        ))
        .activatable_widget(&scale)
        .build();
    threshold_row.add_suffix(&threshold_box);

    let test_button = gtk4::Button::builder()
        .label(ui.test_button)
        .use_underline(true)
        .valign(gtk4::Align::Center)
        .css_classes(vec!["pill".to_string()])
        .build();

    let test_row = libadwaita::ActionRow::builder()
        .title(ui.test_row_title)
        .subtitle(ui.test_row_subtitle)
        .activatable_widget(&test_button)
        .build();
    test_row.add_prefix(&gtk4::Image::from_icon_name("security-high-symbolic"));
    test_row.add_suffix(&test_button);

    let settings_group = libadwaita::PreferencesGroup::builder()
        .title(ui.settings_group_title)
        .build();
    settings_group.add(&account_row);
    settings_group.add(&device_row);
    settings_group.add(&threshold_row);
    settings_group.add(&test_row);

    // ---- PreferencesPage + ToastOverlay + ToolbarView ----
    let prefs_page = libadwaita::PreferencesPage::new();
    prefs_page.add(&preview_group);
    prefs_page.add(&faces_group);
    prefs_page.add(&settings_group);

    let toast_overlay = libadwaita::ToastOverlay::new();
    toast_overlay.set_child(Some(&prefs_page));

    let toolbar_view = libadwaita::ToolbarView::builder()
        .content(&toast_overlay)
        .build();
    toolbar_view.add_top_bar(&header);

    let window = libadwaita::ApplicationWindow::builder()
        .application(app)
        .title(ui.app_title)
        .width_request(360)
        .default_width(560)
        .default_height(780)
        .content(&toolbar_view)
        .build();

    let controller = CaptureController::new(
        &config.detector_model_path(),
        config.detector_threshold(),
        &config.device(),
    );

    let state = Rc::new(GuiState {
        window: window.clone(),
        controller: RefCell::new(controller),
        picture,
        status_icon,
        status_label,
        camera_paths,
        threshold_label,
        config_path,
        toast_overlay,
        faces_group,
        face_rows: RefCell::new(Vec::new()),
        faces: RefCell::new(Vec::new()),
        add_button,
        test_button,
        busy: Cell::new(false),
        username,
        max_faces,
        locale,
        ui,
    });

    setup_actions(app, &window, &state);
    setup_callbacks(&state, &device_row, &threshold_adj);
    refresh_faces(&state);

    state.controller.borrow_mut().start();

    let state_clone = Rc::clone(&state);
    glib::timeout_add_local(std::time::Duration::from_millis(33), move || {
        update_preview(&state_clone);
        glib::ControlFlow::Continue
    });

    window.present();

    // Show the GNOME Tour-style onboarding popup on first launch when no faces
    // are enrolled yet.
    if !welcome::has_seen_welcome() && state.faces.borrow().is_empty() {
        let s = Rc::clone(&state);
        glib::idle_add_local_once(move || {
            open_welcome_tour(&s);
        });
    }
}

fn open_welcome_tour(state: &Rc<GuiState>) {
    let has_faces = !state.faces.borrow().is_empty();
    let s = Rc::clone(state);
    welcome::present_welcome_dialog(&state.window, state.locale, has_faces, move || {
        open_add_face_dialog(&s);
    });
}

fn setup_actions(
    app: &libadwaita::Application,
    window: &libadwaita::ApplicationWindow,
    state: &Rc<GuiState>,
) {
    let quit_action = gio::SimpleAction::new("quit", None);
    let app_clone = app.clone();
    quit_action.connect_activate(move |_, _| app_clone.quit());
    app.add_action(&quit_action);
    app.set_accels_for_action("app.quit", &["<Primary>q"]);

    let test_action = gio::SimpleAction::new("test-auth", None);
    let s = Rc::clone(state);
    test_action.connect_activate(move |_, _| {
        trigger_test_auth(&s);
    });
    window.add_action(&test_action);
    app.set_accels_for_action("win.test-auth", &["<Primary>t"]);

    let add_action = gio::SimpleAction::new("add-face", None);
    let s = Rc::clone(state);
    add_action.connect_activate(move |_, _| {
        open_add_face_dialog(&s);
    });
    window.add_action(&add_action);
    app.set_accels_for_action("win.add-face", &["<Primary>n"]);

    let tour_action = gio::SimpleAction::new("welcome-tour", None);
    let s = Rc::clone(state);
    tour_action.connect_activate(move |_, _| {
        open_welcome_tour(&s);
    });
    window.add_action(&tour_action);

    let about_action = gio::SimpleAction::new("about", None);
    let s = Rc::clone(state);
    about_action.connect_activate(move |_, _| {
        let about = libadwaita::AboutDialog::builder()
            .application_name(s.ui.app_title)
            .application_icon(APP_ID)
            .version(env!("CARGO_PKG_VERSION"))
            .developer_name("JesusChapman")
            .developers(vec!["JesusChapman <developer@jesuschapman.me>".to_string()])
            .designers(vec!["JesusChapman <developer@jesuschapman.me>".to_string()])
            .website("https://github.com/JesusChapman/authFace")
            .issue_url("https://github.com/JesusChapman/authFace/issues")
            .license_type(gtk4::License::MitX11)
            .comments(s.ui.about_comments)
            .build();
        about.add_link("developer@jesuschapman.me", "mailto:developer@jesuschapman.me");
        about.present(Some(&s.window));
    });
    window.add_action(&about_action);
}

fn setup_callbacks(
    state: &Rc<GuiState>,
    device_row: &libadwaita::ComboRow,
    threshold_adj: &gtk4::Adjustment,
) {
    let s = Rc::clone(state);
    device_row.connect_selected_notify(move |row| {
        let idx = row.selected() as usize;
        if let Some(device) = s.camera_paths.get(idx).cloned() {
            s.controller.borrow_mut().set_device(&device);
            if let Err(e) = save_setting(&s.config_path, "device", &format!("{device:?}")) {
                show_toast(&s, &format!("{e}"));
            }
        }
    });

    let s = Rc::clone(state);
    threshold_adj.connect_value_changed(move |adj| {
        let val = adj.value() as f32;
        s.threshold_label.set_text(&format!("{val:.2}"));
        if let Err(e) = save_setting(&s.config_path, "threshold", &format!("{val:.2}")) {
            show_toast(&s, &format!("{e}"));
        }
    });

    let s = Rc::clone(state);
    state.add_button.connect_clicked(move |_| {
        open_add_face_dialog(&s);
    });

    let s = Rc::clone(state);
    state.test_button.connect_clicked(move |_| {
        trigger_test_auth(&s);
    });
}

fn next_default_alias(state: &GuiState) -> String {
    let faces = state.faces.borrow();
    let mut n: u32 = 1;
    loop {
        let candidate = state.locale.default_face_alias(n);
        if !faces.iter().any(|f| f.alias.eq_ignore_ascii_case(&candidate)) {
            return candidate;
        }
        n = n.saturating_add(1);
    }
}

fn format_timestamp(ts: u64) -> String {
    if ts == 0 {
        return String::new();
    }
    glib::DateTime::from_unix_local(ts as i64)
        .ok()
        .and_then(|dt| dt.format("%Y-%m-%d").ok())
        .map(|s| s.to_string())
        .unwrap_or_default()
}

fn refresh_faces(state: &Rc<GuiState>) {
    // Remove previous rows from the PreferencesGroup.
    for widget in state.face_rows.borrow_mut().drain(..) {
        state.faces_group.remove(&widget);
    }

    let faces = if state.username.is_empty() {
        Vec::new()
    } else {
        load_metadata(&state.username, Path::new(DEFAULT_METADATA_DIR))
    };

    let count = faces.len();
    let max_faces = state.max_faces;
    state.faces_group.set_description(Some(&format!(
        "{count} {} {max_faces} {}",
        state.ui.of_word, state.ui.faces_enrolled_word
    )));

    let can_add = !state.busy.get() && !state.username.is_empty() && count < max_faces;
    state.add_button.set_sensitive(can_add);
    state.add_button.set_tooltip_text(Some(if count >= max_faces {
        state.ui.add_face_limit_tooltip
    } else {
        state.ui.add_face_tooltip
    }));

    state.test_button.set_sensitive(!state.busy.get() && !state.username.is_empty());

    let mut rows = state.face_rows.borrow_mut();

    if faces.is_empty() {
        let status = libadwaita::StatusPage::builder()
            .icon_name("face-smile-symbolic")
            .title(state.ui.faces_empty_title)
            .description(state.ui.faces_empty_description)
            .css_classes(vec!["compact".to_string()])
            .build();
        let card = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .css_classes(vec!["card".to_string()])
            .build();
        card.append(&status);
        state.faces_group.add(&card);
        rows.push(card.upcast());
    } else {
        for face in &faces {
            let date = format_timestamp(face.created_at);
            let subtitle = if date.is_empty() {
                format!("{} {}", face.captures, state.ui.captures_word)
            } else {
                format!("{} {} · {date}", face.captures, state.ui.captures_word)
            };

            let row = libadwaita::ActionRow::builder()
                .title(glib::markup_escape_text(&face.alias))
                .subtitle(glib::markup_escape_text(&subtitle))
                .build();
            row.add_prefix(&gtk4::Image::from_icon_name("avatar-default-symbolic"));

            let improve_btn = gtk4::Button::builder()
                .icon_name("view-refresh-symbolic")
                .tooltip_text(state.ui.improve_tooltip)
                .valign(gtk4::Align::Center)
                .css_classes(vec!["flat".to_string()])
                .sensitive(!state.busy.get())
                .build();
            let s = Rc::clone(state);
            let face_id = face.id;
            improve_btn.connect_clicked(move |_| {
                run_privileged_action(&s, PrivilegedAction::Improve { id: face_id });
            });

            let rename_btn = gtk4::Button::builder()
                .icon_name("document-edit-symbolic")
                .tooltip_text(state.ui.rename_tooltip)
                .valign(gtk4::Align::Center)
                .css_classes(vec!["flat".to_string()])
                .sensitive(!state.busy.get())
                .build();
            let s = Rc::clone(state);
            let alias_clone = face.alias.clone();
            rename_btn.connect_clicked(move |_| {
                open_rename_face_dialog(&s, face_id, &alias_clone);
            });

            let delete_btn = gtk4::Button::builder()
                .icon_name("user-trash-symbolic")
                .tooltip_text(state.ui.delete_tooltip)
                .valign(gtk4::Align::Center)
                .css_classes(vec!["flat".to_string()])
                .sensitive(!state.busy.get())
                .build();
            let s = Rc::clone(state);
            let alias_clone = face.alias.clone();
            delete_btn.connect_clicked(move |_| {
                open_delete_face_dialog(&s, face_id, &alias_clone);
            });

            let actions_box = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .spacing(4)
                .valign(gtk4::Align::Center)
                .build();
            actions_box.append(&improve_btn);
            actions_box.append(&rename_btn);
            actions_box.append(&delete_btn);
            row.add_suffix(&actions_box);

            state.faces_group.add(&row);
            rows.push(row.upcast());
        }
    }

    drop(rows);
    *state.faces.borrow_mut() = faces;
}

fn open_add_face_dialog(state: &Rc<GuiState>) {
    if state.busy.get() {
        return;
    }
    if state.username.is_empty() {
        show_toast(state, state.ui.toast_user_unknown);
        return;
    }
    if state.faces.borrow().len() >= state.max_faces {
        show_toast(state, state.ui.add_face_limit_tooltip);
        return;
    }

    let default_alias = next_default_alias(state);
    let entry_row = libadwaita::EntryRow::builder()
        .title(state.ui.alias_row_title)
        .text(&default_alias)
        .activates_default(true)
        .build();

    let list = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .css_classes(vec!["boxed-list".to_string()])
        .build();
    list.append(&entry_row);

    let dialog = libadwaita::AlertDialog::builder()
        .heading(state.ui.add_dialog_title)
        .body(state.ui.add_dialog_body)
        .extra_child(&list)
        .build();
    dialog.add_response("cancel", state.ui.cancel);
    dialog.add_response("enroll", state.ui.enroll);
    dialog.set_response_appearance("enroll", libadwaita::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("enroll"));
    dialog.set_close_response("cancel");

    let dialog_ref = dialog.clone();
    entry_row.connect_changed(move |row| {
        let valid = validate_alias(&row.text()).is_ok();
        dialog_ref.set_response_enabled("enroll", valid);
    });

    let s = Rc::clone(state);
    let entry_clone = entry_row.clone();
    dialog.choose(&state.window, None::<&gio::Cancellable>, move |resp| {
        if resp == "enroll" {
            match validate_alias(&entry_clone.text()) {
                Ok(alias) => run_privileged_action(&s, PrivilegedAction::Enroll { alias }),
                Err(_) => show_toast(&s, s.ui.toast_alias_empty),
            }
        }
    });
}

fn open_rename_face_dialog(state: &Rc<GuiState>, id: u32, current_alias: &str) {
    if state.busy.get() {
        return;
    }
    let entry_row = libadwaita::EntryRow::builder()
        .title(state.ui.alias_row_title)
        .text(current_alias)
        .activates_default(true)
        .build();

    let list = gtk4::ListBox::builder()
        .selection_mode(gtk4::SelectionMode::None)
        .css_classes(vec!["boxed-list".to_string()])
        .build();
    list.append(&entry_row);

    let dialog = libadwaita::AlertDialog::builder()
        .heading(state.ui.rename_dialog_title)
        .extra_child(&list)
        .build();
    dialog.add_response("cancel", state.ui.cancel);
    dialog.add_response("save", state.ui.save);
    dialog.set_response_appearance("save", libadwaita::ResponseAppearance::Suggested);
    dialog.set_default_response(Some("save"));
    dialog.set_close_response("cancel");

    let dialog_ref = dialog.clone();
    entry_row.connect_changed(move |row| {
        let valid = validate_alias(&row.text()).is_ok();
        dialog_ref.set_response_enabled("save", valid);
    });

    let s = Rc::clone(state);
    let entry_clone = entry_row.clone();
    dialog.choose(&state.window, None::<&gio::Cancellable>, move |resp| {
        if resp == "save" {
            match validate_alias(&entry_clone.text()) {
                Ok(alias) => run_privileged_action(&s, PrivilegedAction::Rename { id, alias }),
                Err(_) => show_toast(&s, s.ui.toast_alias_empty),
            }
        }
    });
}

fn open_delete_face_dialog(state: &Rc<GuiState>, id: u32, alias: &str) {
    if state.busy.get() {
        return;
    }
    let dialog = libadwaita::AlertDialog::builder()
        .heading(format!("{} ({alias})", state.ui.delete_dialog_title))
        .body(state.ui.delete_dialog_body)
        .build();
    dialog.add_response("cancel", state.ui.cancel);
    dialog.add_response("revoke", state.ui.revoke);
    dialog.set_response_appearance("revoke", libadwaita::ResponseAppearance::Destructive);
    dialog.set_default_response(Some("cancel"));
    dialog.set_close_response("cancel");

    let s = Rc::clone(state);
    dialog.choose(&state.window, None::<&gio::Cancellable>, move |resp| {
        if resp == "revoke" {
            run_privileged_action(&s, PrivilegedAction::Delete { id });
        }
    });
}

fn trigger_test_auth(state: &Rc<GuiState>) {
    if state.busy.get() {
        return;
    }
    if state.username.is_empty() {
        show_toast(state, state.ui.toast_user_unknown);
        return;
    }
    run_privileged_action(state, PrivilegedAction::Test);
}

#[derive(Clone)]
enum PrivilegedAction {
    Enroll { alias: String },
    Improve { id: u32 },
    Rename { id: u32, alias: String },
    Delete { id: u32 },
    Test,
}

impl PrivilegedAction {
    fn uses_camera(&self) -> bool {
        matches!(
            self,
            PrivilegedAction::Enroll { .. }
                | PrivilegedAction::Improve { .. }
                | PrivilegedAction::Test
        )
    }

    fn command(&self, user: &str) -> Vec<String> {
        match self {
            PrivilegedAction::Enroll { alias } => vec![
                helper_bin("face-enroll"),
                "--user".into(),
                user.into(),
                "--alias".into(),
                alias.clone(),
                "--frames".into(),
                ENROLL_FRAMES.to_string(),
            ],
            PrivilegedAction::Improve { id } => vec![
                helper_bin("face-enroll"),
                "--user".into(),
                user.into(),
                "--improve".into(),
                "--id".into(),
                id.to_string(),
                "--frames".into(),
                ENROLL_FRAMES.to_string(),
            ],
            PrivilegedAction::Rename { id, alias } => vec![
                helper_bin("face-enroll"),
                "--user".into(),
                user.into(),
                "--rename".into(),
                id.to_string(),
                "--alias".into(),
                alias.clone(),
            ],
            PrivilegedAction::Delete { id } => vec![
                helper_bin("face-enroll"),
                "--user".into(),
                user.into(),
                "--delete".into(),
                id.to_string(),
            ],
            PrivilegedAction::Test => vec![helper_bin("face-auth"), "--verify".into(), user.into()],
        }
    }

    fn describe(&self, status: std::process::ExitStatus, stderr: &str, ui: &GuiMessages) -> String {
        let code = status.code().unwrap_or(-1);
        match (self, code) {
            (PrivilegedAction::Test, 0) => ui.toast_face_matched.to_string(),
            (PrivilegedAction::Test, 1) => ui.toast_face_not_matched.to_string(),
            (PrivilegedAction::Enroll { .. }, 0) => ui.toast_enrolled.to_string(),
            (PrivilegedAction::Improve { .. }, 0) => ui.toast_improved.to_string(),
            (PrivilegedAction::Rename { .. }, 0) => ui.toast_renamed.to_string(),
            (PrivilegedAction::Delete { .. }, 0) => ui.toast_revoked.to_string(),
            (_, 126) => ui.toast_cancelled.to_string(),
            (_, 127) => ui.toast_helper_missing.to_string(),
            _ => {
                let detail = stderr.lines().last().unwrap_or("").trim();
                if detail.is_empty() {
                    format!("Failed (exit {code})")
                } else {
                    detail.to_string()
                }
            }
        }
    }
}

fn run_privileged_action(state: &Rc<GuiState>, action: PrivilegedAction) {
    if state.busy.get() {
        return;
    }
    if state.username.is_empty() {
        show_toast(state, state.ui.toast_user_unknown);
        return;
    }

    state.busy.set(true);
    let uses_camera = action.uses_camera();
    if uses_camera {
        state.controller.borrow_mut().stop();
        set_preview_status(state, "camera-photo-symbolic", state.ui.preview_camera_busy, None);
    }
    if matches!(action, PrivilegedAction::Test) {
        state.test_button.set_label(state.ui.testing);
    }
    refresh_faces(state);

    let args = action.command(&state.username);

    // Use the live animated Face ID radial-tick dialog for Enroll & Improve!
    if matches!(
        action,
        PrivilegedAction::Enroll { .. } | PrivilegedAction::Improve { .. }
    ) {
        let (alias_label, is_improve) = match &action {
            PrivilegedAction::Enroll { alias } => (Some(alias.clone()), false),
            PrivilegedAction::Improve { id } => {
                let alias = state
                    .faces
                    .borrow()
                    .iter()
                    .find(|f| f.id == *id)
                    .map(|f| f.alias.clone());
                (alias, true)
            }
            _ => (None, false),
        };

        let s = Rc::clone(state);
        enroll_dialog::present_enroll_dialog(
            &state.window,
            state.locale,
            state.ui,
            alias_label.as_deref(),
            is_improve,
            ENROLL_FRAMES,
            args,
            move |toast_msg| {
                s.busy.set(false);
                s.controller.borrow_mut().start();
                refresh_faces(&s);
                if !toast_msg.is_empty() {
                    show_toast(&s, &toast_msg);
                }
            },
        );
        return;
    }

    let (tx, rx) = async_channel::bounded(1);

    std::thread::spawn(move || {
        let result = std::process::Command::new("pkexec").args(&args).output();
        let _ = tx.send_blocking(result);
    });

    let s = Rc::clone(state);
    glib::spawn_future_local(async move {
        let message = match rx.recv().await {
            Ok(Ok(output)) => {
                let stderr = String::from_utf8_lossy(&output.stderr);
                action.describe(output.status, &stderr, &s.ui)
            }
            Ok(Err(e)) => format!("pkexec: {e}"),
            Err(_) => s.ui.toast_no_result.to_string(),
        };

        s.busy.set(false);
        s.test_button.set_label(s.ui.test_button);
        if uses_camera {
            s.controller.borrow_mut().start();
        }
        refresh_faces(&s);
        show_toast(&s, &message);
    });
}

fn set_preview_status(state: &GuiState, icon: &str, text: &str, css_class: Option<&str>) {
    state.status_icon.set_icon_name(Some(icon));
    state.status_label.set_text(text);
    for cls in ["success", "error"] {
        state.status_icon.remove_css_class(cls);
        state.status_label.remove_css_class(cls);
    }
    if let Some(cls) = css_class {
        state.status_icon.add_css_class(cls);
        state.status_label.add_css_class(cls);
    }
}

fn update_preview(state: &GuiState) {
    let mut latest = None;
    let mut unavailable = None;
    while let Ok(event) = state.controller.borrow_mut().receiver.try_recv() {
        match event {
            PreviewEvent::Frame(f) => latest = Some(f),
            PreviewEvent::Unavailable(msg) => unavailable = Some(msg),
        }
    }

    if state.busy.get() {
        return;
    }

    if let Some(frame) = latest {
        if frame.width > 0 && frame.height > 0 && !frame.data.is_empty() {
            let texture = gdk::MemoryTexture::new(
                frame.width,
                frame.height,
                gdk::MemoryFormat::R8g8b8a8,
                &glib::Bytes::from(&frame.data),
                frame.width as usize * 4,
            );
            state.picture.set_paintable(Some(&texture));

            if frame.face_detected {
                set_preview_status(
                    state,
                    "object-select-symbolic",
                    state.ui.preview_face_detected,
                    Some("success"),
                );
            } else {
                set_preview_status(
                    state,
                    "dialog-error-symbolic",
                    state.ui.preview_no_face,
                    Some("error"),
                );
            }
        }
    } else if let Some(msg) = unavailable {
        set_preview_status(state, "dialog-warning-symbolic", &msg, Some("error"));
    }
}

fn show_toast(state: &GuiState, msg: &str) {
    let toast = libadwaita::Toast::new(msg);
    toast.set_timeout(4);
    state.toast_overlay.add_toast(toast);
}

fn config_path() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("/tmp"))
        .join("face-auth.toml")
}

fn load_system_config() -> face_auth_core::FaceAuthConfig {
    std::fs::read_to_string(face_auth_core::config::SYSTEM_CONFIG_PATH)
        .ok()
        .and_then(|s| toml::from_str::<face_auth_core::FaceAuthConfig>(&s).ok())
        .unwrap_or_default()
}

fn system_threshold_floor() -> f32 {
    load_system_config().threshold()
}

fn system_max_faces() -> u32 {
    load_system_config().max_faces()
}

/// Replace or insert a single top-level key, preserving everything else.
fn save_setting(path: &Path, key: &str, value: &str) -> std::io::Result<()> {
    let existing = std::fs::read_to_string(path).unwrap_or_default();

    let mut lines: Vec<String> = existing
        .lines()
        .filter(|l| !is_assignment_of(l, key))
        .map(str::to_string)
        .collect();
    lines.push(format!("{key} = {value}"));

    let mut body = lines.join("\n");
    body.push('\n');

    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("toml.tmp");
    {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(body.as_bytes())?;
        f.sync_all()?;
    }
    std::fs::rename(&tmp, path)
}

fn is_assignment_of(line: &str, key: &str) -> bool {
    let trimmed = line.trim_start();
    if trimmed.starts_with('#') {
        return false;
    }
    match trimmed.split_once('=') {
        Some((lhs, _)) => lhs.trim() == key,
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_only_the_exact_key() {
        assert!(is_assignment_of("threshold = 0.6", "threshold"));
        assert!(is_assignment_of("  threshold=0.6", "threshold"));
        assert!(!is_assignment_of("detector_threshold = 0.5", "threshold"));
        assert!(!is_assignment_of("# threshold = 0.6", "threshold"));
        assert!(!is_assignment_of("threshold_extra = 1", "threshold"));
        assert!(!is_assignment_of("some comment", "threshold"));
    }

    #[test]
    fn save_setting_preserves_other_keys_and_comments() {
        let dir = std::env::temp_dir().join(format!("face-auth-gui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("face-auth.toml");
        std::fs::write(&path, "# my config\ndevice = \"/dev/video3\"\nthreshold = 0.6\n").unwrap();

        save_setting(&path, "threshold", "0.80").unwrap();
        let out = std::fs::read_to_string(&path).unwrap();

        assert!(out.contains("# my config"));
        assert!(out.contains("device = \"/dev/video3\""));
        assert!(out.contains("threshold = 0.80"));
        assert_eq!(out.matches("threshold =").count(), 1);

        std::fs::remove_dir_all(&dir).unwrap();
    }
}
