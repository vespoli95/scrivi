use std::cell::RefCell;
use std::rc::Rc;

use egui::{pos2, vec2, CursorIcon, Event, FontId, Key, Modifiers, MouseWheelUnit, PointerButton, Pos2, RawInput, Rect, Vec2};
use scrivi::layout::{
    compute_category_grid, compute_heading_layout, compute_pinned_category_stack, CELL_MIN_HEIGHT,
    CELL_MIN_WIDTH, GRID_GAP, PINNED_WINDOW_HEIGHT, PINNED_WINDOW_WIDTH, SUBTODO_INDENT,
};
use scrivi::options::WindowPlatform;
use scrivi::store::{MemoryDb, CATEGORY_EMOJIS};
use scrivi::theme::{palette, priority_highlight_colors, DEFAULT_THEME, FONT_SIZE_BODY};
use scrivi::ui::{
    layout_todo_galley, paint_todo_title, pointer_button, render_multiline_submit_entry,
    todo_checkbox, ScriviApp, MULTILINE_TEXTBOX_MARGIN, SINGLELINE_TEXTBOX_MARGIN,
};

struct TestHarness {
    ctx: egui::Context,
    size: Vec2,
    time: f64,
}

impl TestHarness {
    fn new(width: f32, height: f32) -> Self {
        Self {
            ctx: egui::Context::default(),
            size: vec2(width, height),
            time: 0.0,
        }
    }

    fn step(&mut self, app: &mut ScriviApp, events: Vec<Event>, modifiers: Modifiers) {
        self.time += 1.0 / 60.0;
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, self.size)),
            time: Some(self.time),
            modifiers,
            events,
            ..Default::default()
        };
        let _ = self.ctx.run(raw, |ctx| app.render(ctx));
    }

    fn pump(&mut self, app: &mut ScriviApp) {
        self.step(app, vec![], Modifiers::NONE);
        self.step(app, vec![], Modifiers::NONE);
    }

    fn advance_time(&mut self, seconds: f64) {
        self.time += seconds;
    }

    fn resize(&mut self, app: &mut ScriviApp, width: f32, height: f32) {
        self.size = vec2(width, height);
        self.pump(app);
    }

    fn hover(&mut self, app: &mut ScriviApp, pos: Pos2) {
        self.step(app, vec![Event::PointerMoved(pos)], Modifiers::NONE);
    }

    fn click(&mut self, app: &mut ScriviApp, pos: Pos2) {
        self.step(
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
        );
        self.step(
            app,
            vec![
                Event::PointerMoved(pos),
                Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
        );
        self.pump(app);
    }

    fn replace_text(&mut self, app: &mut ScriviApp, rect: Rect, text: &str) {
        self.click(app, rect.center());
        self.step(
            app,
            vec![
                Event::Key {
                    key: Key::A,
                    physical_key: Some(Key::A),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::COMMAND,
                },
                Event::Key {
                    key: Key::Backspace,
                    physical_key: Some(Key::Backspace),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
        );
        if !text.is_empty() {
            let mut events = Vec::new();
            for (i, chunk) in text.split('\n').enumerate() {
                if i > 0 {
                    events.push(Event::Key {
                        key: Key::Enter,
                        physical_key: Some(Key::Enter),
                        pressed: true,
                        repeat: false,
                        modifiers: Modifiers::SHIFT,
                    });
                }
                if !chunk.is_empty() {
                    events.push(Event::Text(chunk.to_string()));
                }
            }
            self.step(app, events, Modifiers::NONE);
        }
        self.step(app, vec![], Modifiers::NONE);
    }

    fn press_enter(&mut self, app: &mut ScriviApp) {
        self.step(
            app,
            vec![
                Event::Key {
                    key: Key::Enter,
                    physical_key: Some(Key::Enter),
                    pressed: true,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
                Event::Key {
                    key: Key::Enter,
                    physical_key: Some(Key::Enter),
                    pressed: false,
                    repeat: false,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
        );
        self.step(app, vec![], Modifiers::NONE);
    }

    fn drag(&mut self, app: &mut ScriviApp, from: Pos2, to: Pos2) {
        self.step(
            app,
            vec![
                Event::PointerMoved(from),
                Event::PointerButton {
                    pos: from,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
        );
        self.step(
            app,
            vec![Event::PointerMoved(from + vec2(8.0, 2.0))],
            Modifiers::NONE,
        );
        self.step(app, vec![Event::PointerMoved(to)], Modifiers::NONE);
        self.step(
            app,
            vec![
                Event::PointerMoved(to),
                Event::PointerButton {
                    pos: to,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
        );
        self.step(app, vec![], Modifiers::NONE);
    }

    fn scroll(&mut self, app: &mut ScriviApp, pos: Pos2, delta: Vec2) {
        self.step(
            app,
            vec![
                Event::PointerMoved(pos),
                Event::MouseWheel {
                    unit: MouseWheelUnit::Point,
                    delta,
                    modifiers: Modifiers::NONE,
                },
            ],
            Modifiers::NONE,
        );
        self.step(app, vec![], Modifiers::NONE);
    }
}

#[derive(Default)]
struct MockPlatformState {
    pinned: bool,
    startup: bool,
    fail_pin: bool,
    fail_startup: bool,
    fail_read: bool,
}

struct MockPlatform {
    state: Rc<RefCell<MockPlatformState>>,
}

impl WindowPlatform for MockPlatform {
    fn supports_pin(&self) -> bool {
        true
    }

    fn set_pinned(&mut self, _ctx: &egui::Context, pinned: bool) -> Result<(), String> {
        let mut st = self.state.borrow_mut();
        if st.fail_pin {
            return Err("pin failed".into());
        }
        st.pinned = pinned;
        Ok(())
    }

    fn supports_startup(&self) -> bool {
        true
    }

    fn startup_enabled(&mut self) -> Result<bool, String> {
        let st = self.state.borrow();
        if st.fail_read {
            return Err("read failed".into());
        }
        Ok(st.startup)
    }

    fn set_startup(&mut self, enabled: bool) -> Result<(), String> {
        let mut st = self.state.borrow_mut();
        if st.fail_startup {
            return Err("startup failed".into());
        }
        st.startup = enabled;
        Ok(())
    }
}

fn new_app(platform: Box<dyn WindowPlatform>) -> ScriviApp {
    let db = MemoryDb::open_in_memory().unwrap();
    ScriviApp::new(db, platform, None)
}

fn pump_unpinned(h: &mut TestHarness, app: &mut ScriviApp) {
    h.pump(app);
    if app.is_pinned() {
        let pin_rect = app.snapshot().pin_rect.unwrap();
        h.click(app, pin_rect.center());
    }
}

fn find_modal_button(app: &ScriviApp, label: &str) -> Rect {
    app.snapshot()
        .modal_buttons
        .iter()
        .find(|(text, _)| text == label)
        .unwrap_or_else(|| panic!("missing modal button {label:?}: {:?}", app.snapshot().modal_buttons))
        .1
}

fn find_modal_emoji(app: &ScriviApp, emoji: &str) -> Rect {
    app.snapshot()
        .modal_emoji_rects
        .iter()
        .find(|(e, _)| e == emoji)
        .unwrap_or_else(|| panic!("missing modal emoji {emoji:?}"))
        .1
}

#[test]
fn test_multiline_entry_shift_enter_adds_newline() {
    let ctx = egui::Context::default();
    let mut text = "first".to_string();
    let id = egui::Id::new("test_multiline_entry");
    let mut time = 0.0;

    let mut run_frame =
        |text: &mut String, events: Vec<Event>, modifiers: Modifiers, focus: bool| -> Option<String> {
            time += 1.0 / 60.0;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0))),
                time: Some(time),
                modifiers,
                events,
                ..Default::default()
            };
            let mut submitted = None;
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let (_, enter_submit) = render_multiline_submit_entry(
                        ui,
                        id,
                        text,
                        "hint",
                        300.0,
                        2,
                        focus,
                    );
                    if enter_submit {
                        submitted = Some(text.clone());
                    }
                });
            });
            submitted
        };

    run_frame(&mut text, vec![], Modifiers::NONE, true);
    run_frame(&mut text, vec![], Modifiers::NONE, false);

    // Shift+Enter + 's'
    let submitted = run_frame(
        &mut text,
        vec![
            Event::Key {
                key: Key::Enter,
                physical_key: Some(Key::Enter),
                pressed: true,
                repeat: false,
                modifiers: Modifiers::SHIFT,
            },
            Event::Text("s".into()),
        ],
        Modifiers::SHIFT,
        false,
    );
    assert_eq!(text, "first\ns", "Shift+Enter did not insert a newline");
    assert!(submitted.is_none());

    // Plain Enter submits without adding newline
    let submitted = run_frame(
        &mut text,
        vec![Event::Key {
            key: Key::Enter,
            physical_key: Some(Key::Enter),
            pressed: true,
            repeat: false,
            modifiers: Modifiers::NONE,
        }],
        Modifiers::NONE,
        false,
    );
    assert_eq!(submitted.as_deref(), Some("first\ns"));
}

#[test]
fn test_category_ui() {
    let mut app = new_app(Box::new(MockPlatform {
        state: Rc::new(RefCell::new(MockPlatformState::default())),
    }));
    let mut h = TestHarness::new(760.0, 600.0);
    pump_unpinned(&mut h, &mut app);

    assert!(app.db().unwrap().list_categories().is_empty());
    assert!(app.snapshot().empty_categories_rect.is_some());

    // Pick emoji + create "Life"
    let cat_input = app.snapshot().new_cat_input_rect.unwrap();
    h.replace_text(&mut app, cat_input, "Life");
    let cat_emoji = app.snapshot().new_cat_emoji_rect.unwrap();
    h.click(&mut app, cat_emoji.center());
    let home_emoji_rect = find_modal_emoji(&app, "🏠");
    assert_eq!(home_emoji_rect.size(), vec2(48.0, 48.0));
    assert!(CATEGORY_EMOJIS.len() > 24);
    h.click(&mut app, home_emoji_rect.center());

    let add_cat_rect = app.snapshot().new_cat_add_rect.unwrap();
    h.click(&mut app, add_cat_rect.center());

    let cats = app.db().unwrap().list_categories();
    assert_eq!(cats.len(), 1);
    assert_eq!(cats[0].icon, "🏠");
    let life_id = cats[0].id;

    // Draft survives adding another category via Enter
    let life_panel = app.snapshot().category_panels[&life_id].clone();
    h.replace_text(&mut app, life_panel.todo_input_rect, "Keep this draft");
    let cat_input = app.snapshot().new_cat_input_rect.unwrap();
    h.replace_text(&mut app, cat_input, "Work");
    h.press_enter(&mut app);

    let cats = app.db().unwrap().list_categories();
    assert_eq!(cats.len(), 2);
    assert_eq!(app.new_category_name(), "");
    assert_eq!(app.todo_draft(life_id), "Keep this draft");
    let work_id = cats[1].id;

    // Panel stretches to fill available window space (> 340 x 240)
    let life_panel = app.snapshot().category_panels[&life_id].clone();
    assert!(life_panel.card_rect.width() > 340.0);
    assert!(life_panel.card_rect.height() > 240.0);

    // Change emoji and keep draft
    h.replace_text(&mut app, life_panel.todo_input_rect, "Another draft");
    let life_panel = app.snapshot().category_panels[&life_id].clone();
    h.click(&mut app, life_panel.emoji_rect.center());
    let star_rect = find_modal_emoji(&app, "⭐");
    h.click(&mut app, star_rect.center());
    assert_eq!(app.db().unwrap().category(life_id).unwrap().icon, "⭐");
    assert_eq!(app.todo_draft(life_id), "Another draft");

    // Centered heading stays within available rect
    let life_panel = app.snapshot().category_panels[&life_id].clone();
    assert!(life_panel.label_rect.right() <= life_panel.heading_avail_rect.right() + 0.01);

    // Cancel emoji picker leaves icon unchanged
    h.click(&mut app, life_panel.emoji_rect.center());
    let cancel_rect = find_modal_button(&app, "Cancel");
    h.click(&mut app, cancel_rect.center());
    assert_eq!(app.db().unwrap().category(life_id).unwrap().icon, "⭐");

    // Remove icon via "No icon"
    let life_panel = app.snapshot().category_panels[&life_id].clone();
    h.click(&mut app, life_panel.emoji_rect.center());
    let no_icon_rect = find_modal_button(&app, "No icon");
    h.click(&mut app, no_icon_rect.center());
    assert_eq!(app.db().unwrap().category(life_id).unwrap().icon, "");

    // Re-add icon using '+'
    let life_panel = app.snapshot().category_panels[&life_id].clone();
    h.click(&mut app, life_panel.emoji_rect.center());
    let sprout_rect = find_modal_emoji(&app, "🌱");
    h.click(&mut app, sprout_rect.center());
    assert_eq!(app.db().unwrap().category(life_id).unwrap().icon, "🌱");

    // Category color picker: Rose then Default
    let life_panel = app.snapshot().category_panels[&life_id].clone();
    h.click(&mut app, life_panel.color_rect.center());
    let rose_rect = find_modal_button(&app, "Rose");
    h.click(&mut app, rose_rect.center());
    assert_eq!(app.db().unwrap().category(life_id).unwrap().color, "Rose");

    let life_panel = app.snapshot().category_panels[&life_id].clone();
    h.click(&mut app, life_panel.color_rect.center());
    let default_rect = find_modal_button(&app, "Default");
    h.click(&mut app, default_rect.center());
    assert_eq!(app.db().unwrap().category(life_id).unwrap().color, "");

    // Add todo in Work
    let work_panel = app.snapshot().category_panels[&work_id].clone();
    h.replace_text(&mut app, work_panel.todo_input_rect, "Finish report");
    let work_panel = app.snapshot().category_panels[&work_id].clone();
    h.click(&mut app, work_panel.todo_add_rect.center());

    let items = app.db().unwrap().list();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].title, "Finish report");
    assert_eq!(items[0].category_id, work_id);
    assert_eq!(app.todo_draft(work_id), "");
    let todo_id = items[0].id;

    // Complete by clicking title
    let work_panel = app.snapshot().category_panels[&work_id].clone();
    let title_rect = work_panel.todo_rows[0].1.title_rect;
    h.click(&mut app, title_rect.center());
    assert!(app.db().unwrap().todo(todo_id).unwrap().done);

    // Edit dialog size >= 600x320, blank save rejected, trigger failure preserves todo & draft
    let work_panel = app.snapshot().category_panels[&work_id].clone();
    let edit_rect = work_panel.todo_rows[0].1.edit_rect;
    h.click(&mut app, edit_rect.center());
    let modal_rect = app.snapshot().modal_rect.unwrap();
    assert!(
        modal_rect.width() >= 600.0 && modal_rect.height() >= 320.0,
        "edit dialog too small: {modal_rect:?}"
    );
    let edit_input = app.snapshot().modal_input_rect.unwrap();
    h.replace_text(&mut app, edit_input, " ");
    let save_rect = find_modal_button(&app, "Save");
    h.click(&mut app, save_rect.center());
    assert_eq!(app.db().unwrap().todo(todo_id).unwrap().title, "Finish report");
    assert_eq!(app.active_modal_title(), Some("Error"));
    let ok_rect = find_modal_button(&app, "OK");
    h.click(&mut app, ok_rect.center());

    let edit_input = app.snapshot().modal_input_rect.unwrap();
    h.replace_text(&mut app, edit_input, "Finish presentation");
    app.db()
        .unwrap()
        .exec_sql_for_test(
            "CREATE TRIGGER prevent_edit BEFORE UPDATE OF title ON todos
             BEGIN SELECT RAISE(ABORT, 'update blocked'); END;",
        )
        .unwrap();
    let save_rect = find_modal_button(&app, "Save");
    h.click(&mut app, save_rect.center());
    assert_eq!(app.db().unwrap().todo(todo_id).unwrap().title, "Finish report");
    assert_eq!(app.active_modal_title(), Some("Error"));
    let ok_rect = find_modal_button(&app, "OK");
    h.click(&mut app, ok_rect.center());
    app.db()
        .unwrap()
        .exec_sql_for_test("DROP TRIGGER prevent_edit;")
        .unwrap();

    // Enter saves edit preserving completion
    let edit_input = app.snapshot().modal_input_rect.unwrap();
    h.click(&mut app, edit_input.center());
    h.press_enter(&mut app);
    let saved = app.db().unwrap().todo(todo_id).unwrap();
    assert_eq!(saved.title, "Finish presentation");
    assert!(saved.done);

    // Cancel edit discards draft
    let work_panel = app.snapshot().category_panels[&work_id].clone();
    h.click(&mut app, work_panel.todo_rows[0].1.edit_rect.center());
    let edit_input = app.snapshot().modal_input_rect.unwrap();
    h.replace_text(&mut app, edit_input, "Canceled edit");
    let cancel_rect = find_modal_button(&app, "Cancel");
    h.click(&mut app, cancel_rect.center());
    assert_eq!(
        app.db().unwrap().todo(todo_id).unwrap().title,
        "Finish presentation"
    );

    // Delete Work: confirm No keeps it, confirm Yes deletes it and keeps Life's draft
    let work_panel = app.snapshot().category_panels[&work_id].clone();
    h.click(&mut app, work_panel.delete_rect.center());
    assert!(app
        .snapshot()
        .modal_message
        .as_deref()
        .unwrap()
        .contains("all its todos"));
    let no_rect = find_modal_button(&app, "No");
    h.click(&mut app, no_rect.center());
    assert_eq!(app.db().unwrap().list_categories().len(), 2);
    assert_eq!(app.db().unwrap().list().len(), 1);

    let work_panel = app.snapshot().category_panels[&work_id].clone();
    h.click(&mut app, work_panel.delete_rect.center());
    let yes_rect = find_modal_button(&app, "Yes");
    h.click(&mut app, yes_rect.center());
    assert_eq!(app.db().unwrap().list_categories().len(), 1);
    assert!(app.db().unwrap().list().is_empty());
    assert_eq!(app.todo_draft(life_id), "Another draft");
}

#[test]
fn test_window_options() {
    let state = Rc::new(RefCell::new(MockPlatformState {
        startup: true,
        ..Default::default()
    }));
    let mut app = new_app(Box::new(MockPlatform {
        state: state.clone(),
    }));
    let mut h = TestHarness::new(760.0, 600.0);
    h.pump(&mut app);

    // Starts pinned on platforms that support pinning
    assert!(app.is_pinned());
    assert!(state.borrow().pinned);

    // Failed unpin keeps it pinned and surfaces an error
    state.borrow_mut().fail_pin = true;
    let pin_rect = app.snapshot().pin_rect.unwrap();
    h.click(&mut app, pin_rect.center());
    assert!(app.is_pinned());
    assert!(state.borrow().pinned);
    assert_eq!(app.active_modal_title(), Some("Error"));
    let ok_rect = find_modal_button(&app, "OK");
    h.click(&mut app, ok_rect.center());

    // Unpin succeeds
    state.borrow_mut().fail_pin = false;
    let pin_rect = app.snapshot().pin_rect.unwrap();
    h.click(&mut app, pin_rect.center());
    assert!(!app.is_pinned());
    assert!(!state.borrow().pinned);

    // Pin -> error on unpin -> Unpin
    let pin_rect = app.snapshot().pin_rect.unwrap();
    h.click(&mut app, pin_rect.center());
    assert!(app.is_pinned());
    assert!(state.borrow().pinned);

    state.borrow_mut().fail_pin = true;
    let pin_rect = app.snapshot().pin_rect.unwrap();
    h.click(&mut app, pin_rect.center());
    assert!(app.is_pinned());
    assert!(state.borrow().pinned);
    assert_eq!(app.active_modal_title(), Some("Error"));
    let ok_rect = find_modal_button(&app, "OK");
    h.click(&mut app, ok_rect.center());

    state.borrow_mut().fail_pin = false;
    let pin_rect = app.snapshot().pin_rect.unwrap();
    h.click(&mut app, pin_rect.center());
    assert!(!app.is_pinned());
    assert!(!state.borrow().pinned);

    // Open Settings -> change theme to Ocean -> fail Rose -> revert
    let settings_rect = app.snapshot().settings_rect.unwrap();
    h.click(&mut app, settings_rect.center());
    assert_eq!(app.active_modal_title(), Some("Settings"));

    let combo_rect = app.snapshot().modal_theme_combo_rect.unwrap();
    h.click(&mut app, combo_rect.center());
    let ocean_rect = app
        .snapshot()
        .modal_theme_items
        .iter()
        .find(|(t, _)| t == "Ocean")
        .unwrap()
        .1;
    h.click(&mut app, ocean_rect.center());
    assert_eq!(app.db().unwrap().app_theme(), "Ocean");

    app.db()
        .unwrap()
        .exec_sql_for_test(
            "CREATE TRIGGER prevent_theme_update BEFORE UPDATE ON settings
             BEGIN SELECT RAISE(ABORT, 'theme blocked'); END;",
        )
        .unwrap();
    let combo_rect = app.snapshot().modal_theme_combo_rect.unwrap();
    h.click(&mut app, combo_rect.center());
    let rose_rect = app
        .snapshot()
        .modal_theme_items
        .iter()
        .find(|(t, _)| t == "Rose")
        .unwrap()
        .1;
    h.click(&mut app, rose_rect.center());
    assert_eq!(app.db().unwrap().app_theme(), "Ocean");
    assert_eq!(app.active_modal_title(), Some("Error"));
    let ok_rect = find_modal_button(&app, "OK");
    h.click(&mut app, ok_rect.center());

    // Startup checkbox
    assert!(app.snapshot().modal_startup_checked);
    let check_rect = app.snapshot().modal_startup_check_rect.unwrap();
    h.click(&mut app, check_rect.center());
    assert!(!state.borrow().startup);
    assert!(!app.snapshot().modal_startup_checked);

    state.borrow_mut().fail_startup = true;
    let check_rect = app.snapshot().modal_startup_check_rect.unwrap();
    h.click(&mut app, check_rect.center());
    assert!(!state.borrow().startup);
    assert!(!app.snapshot().modal_startup_checked);
    assert_eq!(app.active_modal_title(), Some("Error"));
    let ok_rect = find_modal_button(&app, "OK");
    h.click(&mut app, ok_rect.center());

    state.borrow_mut().fail_startup = false;
    let check_rect = app.snapshot().modal_startup_check_rect.unwrap();
    h.click(&mut app, check_rect.center());
    assert!(state.borrow().startup);
    assert!(app.snapshot().modal_startup_checked);

    let close_rect = find_modal_button(&app, "Close");
    h.click(&mut app, close_rect.center());

    // Startup read failure disables control & still allows pinning afterwards
    state.borrow_mut().fail_read = true;
    let settings_rect = app.snapshot().settings_rect.unwrap();
    h.click(&mut app, settings_rect.center());
    assert_eq!(app.active_modal_title(), Some("Error"));
    assert_eq!(app.snapshot().modal_message.as_deref(), Some("read failed"));
    let ok_rect = find_modal_button(&app, "OK");
    h.click(&mut app, ok_rect.center());

    assert!(app.snapshot().modal_startup_disabled);
    let close_rect = find_modal_button(&app, "Close");
    h.click(&mut app, close_rect.center());

    let pin_rect = app.snapshot().pin_rect.unwrap();
    h.click(&mut app, pin_rect.center());
    assert!(app.is_pinned());
}

#[test]
fn test_delete_completed_from_board_and_open_dated_history() {
    let mut db = MemoryDb::open_in_memory().unwrap();
    let home = db.add_category("Home").unwrap();
    let work = db.add_category("Work").unwrap();
    let dishes = db.add_in_category("Wash dishes", home).unwrap();
    let email = db.add_in_category("Send email", work).unwrap();
    let notes = db.add_in_category("Write notes", work).unwrap();
    let mut snapshot = db.export_sync_snapshot();
    for item in &mut snapshot.todos {
        if item.title == "Wash dishes" {
            item.done = true;
            item.completed_at = Some(1_704_110_400_000);
        } else if item.title == "Send email" {
            item.done = true;
            item.completed_at = Some(1_704_283_200_000);
        }
    }
    db.apply_sync_snapshot(&snapshot).unwrap();

    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(450.0, 600.0);
    pump_unpinned(&mut h, &mut app);

    assert!(app.snapshot().delete_completed_enabled);
    let delete = app.snapshot().delete_completed_rect.unwrap();
    h.click(&mut app, delete.center());

    let db = app.db().unwrap();
    assert!(db.todo(dishes).is_none());
    assert!(db.todo(email).is_none());
    assert!(db.todo(notes).is_some());
    assert_eq!(db.list_categories()[0].id, work);
    assert!(!app.snapshot().delete_completed_enabled);

    let completed = app.snapshot().completed_page_rect.unwrap();
    h.click(&mut app, completed.center());
    assert_eq!(app.snapshot().completed_date_headers.len(), 2);
    assert_eq!(
        app.snapshot().completed_item_titles,
        ["Send email", "Wash dishes"]
    );

    let back = app.snapshot().completed_back_rect.unwrap();
    h.click(&mut app, back.center());
    assert!(app.snapshot().completed_page_rect.is_some());
}

#[test]
fn test_drag_categories_and_todos() {
    let mut db = MemoryDb::open_in_memory().unwrap();
    let life_id = db.add_category("Life").unwrap();
    let work_id = db.add_category("Work").unwrap();
    let home_id = db.add_category("Home").unwrap();
    for title in ["A", "B", "C"] {
        db.add_in_category(title, life_id).unwrap();
    }
    db.add_in_category("D", work_id).unwrap();

    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(1200.0, 600.0);
    pump_unpinned(&mut h, &mut app);

    // Reorder C above A inside Life
    let life = &app.snapshot().category_panels[&life_id];
    let from = life.todo_rows[2].1.handle_rect.center();
    let r0 = life.todo_rows[0].1.row_rect;
    let to = pos2(r0.center().x, r0.top() + r0.height() * 0.25);
    h.drag(&mut app, from, to);

    let got = app.db().unwrap().list_category_todos(life_id);
    assert_eq!(
        got.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        vec!["C", "A", "B"]
    );

    // Move B from Life to top of Work
    let life = &app.snapshot().category_panels[&life_id];
    let work = &app.snapshot().category_panels[&work_id];
    let from = life.todo_rows[2].1.handle_rect.center();
    let w0 = work.todo_rows[0].1.row_rect;
    let to = pos2(w0.center().x, w0.top() + w0.height() * 0.25);
    h.drag(&mut app, from, to);

    let got = app.db().unwrap().list_category_todos(work_id);
    assert_eq!(
        got.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        vec!["B", "D"]
    );

    // Drag Work card onto left half of Life card
    let life_card = app.snapshot().category_panels[&life_id].card_rect;
    let work_handle = app.snapshot().category_panels[&work_id].handle_rect.center();
    let to = pos2(
        life_card.left() + life_card.width() * 0.1,
        life_card.center().y,
    );
    h.drag(&mut app, work_handle, to);

    let cats = app.db().unwrap().list_categories();
    assert_eq!(cats[0].name, "Work");
    assert_eq!(cats[1].name, "Life");

    // Drag C from Life onto empty Home card
    let life = &app.snapshot().category_panels[&life_id];
    let home_card = app.snapshot().category_panels[&home_id].card_rect;
    let from = life.todo_rows[0].1.handle_rect.center();
    h.drag(&mut app, from, home_card.center());
    let home_todos = app.db().unwrap().list_category_todos(home_id);
    assert_eq!(home_todos.len(), 1);
    assert_eq!(home_todos[0].title, "C");

    // Single column vertical category drag using target's lower half
    h.resize(&mut app, 400.0, 900.0);
    let work_handle = app.snapshot().category_panels[&work_id].handle_rect.center();
    let life_card = app.snapshot().category_panels[&life_id].card_rect;
    let to = pos2(
        life_card.left() + life_card.width() * 0.2,
        life_card.top() + life_card.height() * 0.8,
    );
    h.drag(&mut app, work_handle, to);
    let cats = app.db().unwrap().list_categories();
    assert_eq!(cats[0].name, "Life");
    assert_eq!(cats[1].name, "Work");
}

#[test]
fn test_nested_scroll_propagates_at_edges() {
    let mut db = MemoryDb::open_in_memory().unwrap();
    let mut first_id = 0;
    for (i, name) in ["Life", "Work", "Home", "Other"].iter().enumerate() {
        let id = db.add_category(name).unwrap();
        if i == 0 {
            first_id = id;
        }
    }
    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(400.0, 400.0);
    pump_unpinned(&mut h, &mut app);

    let inner_rect = app.snapshot().category_panels[&first_id].scroll_rect;
    h.scroll(&mut app, inner_rect.center(), vec2(0.0, -80.0));
    assert!(
        app.outer_scroll_offset() > 0.0,
        "scrolling over an empty category did not scroll the category grid"
    );
    let offset = app.outer_scroll_offset();

    let cat_input = app.snapshot().new_cat_input_rect.unwrap();
    h.replace_text(&mut app, cat_input, "Another");
    let add_rect = app.snapshot().new_cat_add_rect.unwrap();
    h.click(&mut app, add_rect.center());

    assert!(
        (app.outer_scroll_offset() - offset).abs() < 0.01,
        "adding a category changed scroll position from {offset} to {}",
        app.outer_scroll_offset()
    );
}

#[test]
fn test_drag_auto_scroll_targets() {
    let mut db = MemoryDb::open_in_memory().unwrap();
    let life_id = db.add_category("Life").unwrap();
    for name in ["Work", "Home", "Other"] {
        db.add_category(name).unwrap();
    }
    for _ in 0..20 {
        db.add_in_category("Task", life_id).unwrap();
    }
    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(400.0, 400.0);
    pump_unpinned(&mut h, &mut app);

    let outer_rect = app.snapshot().outer_scroll_rect;
    app.scroll_near(pos2(outer_rect.left() + 20.0, outer_rect.bottom() - 5.0));
    assert!(
        app.outer_scroll_offset() > 0.0,
        "dragging at the grid edge did not scroll categories"
    );

    app.set_outer_scroll_offset_for_test(0.0);
    h.pump(&mut app);

    let inner_rect = app.snapshot().category_panels[&life_id].scroll_rect;
    app.scroll_near(pos2(inner_rect.left() + 20.0, inner_rect.bottom() - 5.0));
    assert!(
        app.inner_scroll_offset(life_id) > 0.0,
        "dragging at the category edge did not scroll todos"
    );
}

#[test]
fn test_wrapped_todos_resize_and_scroll() {
    let mut db = MemoryDb::open_in_memory().unwrap();
    let life_id = db.add_category("Life").unwrap();
    for title in [
        "A long task with several words that should wrap across multiple lines in a narrow category",
        "Another long task with several words to check that the rows do not overlap each other",
        "A third task that keeps the list taller than the available space",
        "And a fourth long task to make the inner list scroll",
    ] {
        db.add_in_category(title, life_id).unwrap();
    }
    db.add_category("Work").unwrap();
    db.add_category("Home").unwrap();

    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(400.0, 360.0);
    pump_unpinned(&mut h, &mut app);

    let verify = |app: &ScriviApp| {
        let panel = &app.snapshot().category_panels[&life_id];
        let mut bottom = f32::NEG_INFINITY;
        for &(todo_id, ref row) in &panel.todo_rows {
            let metrics = &app.snapshot().title_metrics[&todo_id];
            assert!(
                metrics.rect.height() + 0.01 >= metrics.required_height,
                "wrapped title is clipped: rect={:?} required={}",
                metrics.rect,
                metrics.required_height
            );
            if bottom.is_finite() {
                assert!(row.row_rect.top() + 0.01 >= bottom, "wrapped rows overlap");
            }
            bottom = row.row_rect.bottom();
        }
        assert!(
            bottom - panel.scroll_rect.top() <= panel.content_height + 1.0,
            "scroll content excludes wrapped rows"
        );
    };

    verify(&app);

    let inner_rect = app.snapshot().category_panels[&life_id].scroll_rect;
    h.scroll(&mut app, inner_rect.center(), vec2(0.0, -80.0));
    assert!(
        app.inner_scroll_offset(life_id) > 0.0,
        "long category did not scroll its own items"
    );

    app.set_inner_scroll_offset_for_test(life_id, 10_000.0);
    h.pump(&mut app);
    let inner_rect = app.snapshot().category_panels[&life_id].scroll_rect;
    h.scroll(&mut app, inner_rect.center(), vec2(0.0, -80.0));
    assert!(
        app.outer_scroll_offset() > 0.0,
        "scrolling at the end of a category did not continue scrolling the grid"
    );

    app.set_outer_scroll_offset_for_test(0.0);
    h.resize(&mut app, 760.0, 360.0);
    verify(&app);
    h.resize(&mut app, 400.0, 360.0);
    verify(&app);
}

#[test]
fn test_todo_strikethrough_follows_rendered_text() {
    let ctx = egui::Context::default();
    let p = palette(DEFAULT_THEME);
    for title in [
        "Buy milk",
        "A very long completed todo that wraps",
        "Résumé 日本語",
    ] {
        for width in [200.0_f32, 80.0] {
            let mut metrics_out = None;
            let raw = RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 400.0))),
                ..Default::default()
            };
            let _ = ctx.run(raw, |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    let galley = layout_todo_galley(
                        ui,
                        title,
                        width,
                        FontId::proportional(14.0),
                        p.muted,
                    );
                    let required = galley.size().y + 8.0;
                    let rect = Rect::from_min_size(Pos2::ZERO, vec2(width + 8.0, required));
                    let m = paint_todo_title(ui, rect, 4.0, 4.0, galley, required, true, p.muted);
                    metrics_out = Some(m);
                });
            });
            let metrics = metrics_out.unwrap();
            let mut rendered = String::new();
            for line in &metrics.lines {
                rendered.push_str(&line.text);
                if line.text.chars().any(|c| !c.is_whitespace()) {
                    let (a, b) = line
                        .strike_segment
                        .expect("non-empty line should have strikethrough");
                    assert!(a.x >= line.text_rect.left() - 0.5);
                    assert!(b.x <= line.text_rect.right() + 0.5);
                    assert!(b.x > a.x);
                }
            }
            let rendered_compact: String = rendered.chars().filter(|c| !c.is_whitespace()).collect();
            let title_compact: String = title.chars().filter(|c| !c.is_whitespace()).collect();
            assert_eq!(rendered_compact, title_compact, "wrapped text lost content");
        }
    }
}

#[test]
fn test_category_rows_fill_available_width() {
    for width in [300.0_f32, 340.0, 760.0, 1200.0] {
        let grid = compute_category_grid(5, vec2(width, 600.0), vec2(340.0, 320.0), GRID_GAP);
        let rects = &grid.rects;
        let mut start = 0;
        while start < rects.len() {
            let mut end = start;
            while end + 1 < rects.len() && (rects[end + 1].top() - rects[start].top()).abs() < 0.01
            {
                end += 1;
            }
            assert!((rects[start].left() - 0.0).abs() < 0.01);
            assert!(
                (width - rects[end].right()).abs() < 0.01,
                "row does not fill width {width}"
            );
            for i in (start + 1)..=end {
                let gap = rects[i].left() - rects[i - 1].right();
                assert!((gap - GRID_GAP).abs() < 0.01);
                assert!((rects[i].width() - rects[start].width()).abs() < 0.01);
            }
            start = end + 1;
        }
        let last = rects.last().unwrap();
        assert!(last.height() >= 320.0);
        assert!(grid.content_height.max(600.0) >= last.bottom() - 0.01);
    }

    let single = compute_category_grid(1, vec2(760.0, 600.0), vec2(340.0, 320.0), GRID_GAP);
    assert_eq!(single.rects[0].size(), vec2(760.0, 600.0));
}

#[test]
fn test_category_heading_fits_and_truncates() {
    let ctx = egui::Context::default();
    let _ = ctx.run(RawInput::default(), |_| {});
    let text_width = ctx.fonts(|f| {
        f.layout_no_wrap("Life".into(), FontId::proportional(16.0), egui::Color32::WHITE)
            .size()
            .x
    }) + 6.0;

    let heading = compute_heading_layout(
        Rect::from_min_size(Pos2::ZERO, vec2(220.0, 40.0)),
        vec2(40.0, 40.0),
        text_width,
        6.0,
    );
    assert!(heading.label_rect.width() >= text_width - 0.01);
    let left_margin = heading.icon_rect.left();
    let right_margin = 220.0 - heading.label_rect.right();
    assert!((left_margin - right_margin).abs() < 0.01);

    let narrow = compute_heading_layout(
        Rect::from_min_size(Pos2::ZERO, vec2(60.0, 40.0)),
        vec2(40.0, 40.0),
        text_width,
        6.0,
    );
    assert!(narrow.label_rect.right() <= 60.01);
}

#[test]
fn test_category_grid_resizes_in_scroll() {
    let mut db = MemoryDb::open_in_memory().unwrap();
    for name in ["Life", "Work", "Home", "Other"] {
        db.add_category_with_icon(name, "").unwrap();
    }
    let groups = db.list_categories();
    let last_id = groups.last().unwrap().id;

    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(1200.0, 600.0);

    for width in [1200.0_f32, 400.0, 760.0, 1200.0] {
        if width == 1200.0 && app.is_pinned() {
            pump_unpinned(&mut h, &mut app);
        }
        h.resize(&mut app, width, 600.0);
        let snap = app.snapshot();
        let last_card = snap.category_panels[&last_id].card_rect;
        let outer = snap.outer_scroll_rect;
        assert!(
            last_card.bottom() - outer.top() <= snap.outer_content_height + 0.01,
            "last category outside scroll content after resizing to {width}"
        );
        assert!(
            (last_card.right() - outer.right()).abs() < 0.01,
            "last row does not fill grid after resizing to {width}"
        );
    }
}

#[test]
fn test_button_and_title_cursors() {
    let ctx = egui::Context::default();
    let mut time = 0.0;

    let mut run_widgets = |pointer: Option<Pos2>| -> (CursorIcon, Rect, Rect, Rect) {
        time += 1.0 / 60.0;
        let mut btn_rect = Rect::NOTHING;
        let mut dis_rect = Rect::NOTHING;
        let mut check_rect = Rect::NOTHING;
        let events = pointer.map(|p| vec![Event::PointerMoved(p)]).unwrap_or_default();
        let raw = RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(400.0, 200.0))),
            time: Some(time),
            events,
            ..Default::default()
        };
        let out = ctx.run(raw, |ctx| {
            egui::CentralPanel::default().show(ctx, |ui| {
                btn_rect = pointer_button(ui, "Add", true, DEFAULT_THEME).rect;
                dis_rect = pointer_button(ui, "Disabled", false, DEFAULT_THEME).rect;
                let (cr, _) = ui.allocate_exact_size(vec2(20.0, 20.0), egui::Sense::hover());
                check_rect = cr;
                todo_checkbox(ui, cr, egui::Id::new("c"), false, DEFAULT_THEME);
            });
        });
        (out.platform_output.cursor_icon, btn_rect, dis_rect, check_rect)
    };

    let (_, btn_rect, dis_rect, check_rect) = run_widgets(None);
    assert_eq!(run_widgets(Some(btn_rect.center())).0, CursorIcon::PointingHand);
    assert_eq!(run_widgets(Some(dis_rect.center())).0, CursorIcon::Default);
    assert_eq!(run_widgets(Some(check_rect.center())).0, CursorIcon::PointingHand);

    // Clickable todo title cursor
    let mut db = MemoryDb::open_in_memory().unwrap();
    let cat_id = db.add_category("Life").unwrap();
    db.add_in_category("Task", cat_id).unwrap();
    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(760.0, 600.0);
    pump_unpinned(&mut h, &mut app);
    let title_rect = app.snapshot().category_panels[&cat_id].todo_rows[0]
        .1
        .title_rect;
    h.hover(&mut app, title_rect.center());
    assert_eq!(app.last_cursor_icon(), CursorIcon::PointingHand);
}

#[test]
fn test_layout_stays_within_window_right_edge() {
    let widths = [300.0_f32, 400.0, 760.0, 1200.0];
    let assert_within_window = |app: &ScriviApp, width: f32, label: &str| {
        let max_right = width - 12.0;
        let snap = app.snapshot();
        let settings_rect = snap.settings_rect.expect("settings button missing");
        let add_cat_rect = snap.new_cat_add_rect.expect("add category button missing");

        assert!(
            settings_rect.right() <= max_right + 0.01,
            "{label} @ {width}: settings_rect {} exceeds {max_right}",
            settings_rect.right()
        );
        assert!(
            add_cat_rect.right() <= max_right + 0.01,
            "{label} @ {width}: new_cat_add_rect {} exceeds {max_right}",
            add_cat_rect.right()
        );
        assert!(
            (add_cat_rect.right() - settings_rect.right()).abs() < 0.01,
            "{label} @ {width}: new_cat_add_rect {} != settings_rect {}",
            add_cat_rect.right(),
            settings_rect.right()
        );
        assert!(
            snap.outer_scroll_rect.right() <= max_right + 0.01,
            "{label} @ {width}: outer_scroll_rect {} exceeds {max_right}",
            snap.outer_scroll_rect.right()
        );

        for (&cat_id, panel) in &snap.category_panels {
            assert!(
                panel.card_rect.right() <= max_right + 0.01,
                "{label} @ {width} cat {cat_id}: card_rect {} exceeds {max_right}",
                panel.card_rect.right()
            );
            let inner_right = panel.card_rect.right() - 16.0;
            assert!(
                panel.delete_rect.right() <= inner_right + 0.01,
                "{label} @ {width} cat {cat_id}: delete_rect {} exceeds {inner_right}",
                panel.delete_rect.right()
            );
            assert!(
                panel.color_rect.right() < panel.delete_rect.left(),
                "{label} @ {width} cat {cat_id}: color_rect {} overlaps delete_rect {}",
                panel.color_rect.right(),
                panel.delete_rect.left()
            );
            assert!(
                panel.todo_input_rect.right() < panel.todo_add_rect.left(),
                "{label} @ {width} cat {cat_id}: todo_input_rect {} overlaps todo_add_rect {}",
                panel.todo_input_rect.right(),
                panel.todo_add_rect.left()
            );
            assert!(
                panel.todo_add_rect.right() <= inner_right + 0.01,
                "{label} @ {width} cat {cat_id}: todo_add_rect {} exceeds {inner_right}",
                panel.todo_add_rect.right()
            );
            assert!(
                panel.scroll_rect.right() <= inner_right + 0.01,
                "{label} @ {width} cat {cat_id}: scroll_rect {} exceeds {inner_right}",
                panel.scroll_rect.right()
            );
            let resize_rect = panel
                .resize_handle_rect
                .expect("unpinned category should expose resize_handle_rect");
            let width_resize_rect = panel
                .width_resize_handle_rect
                .expect("unpinned category should expose width_resize_handle_rect");
            let corner_resize_rect = panel
                .corner_resize_handle_rect
                .expect("unpinned category should expose corner_resize_handle_rect");
            assert!(
                resize_rect.right() <= corner_resize_rect.left() + 0.01
                    && resize_rect.top() >= panel.scroll_rect.bottom() - 0.01
                    && resize_rect.bottom() <= panel.card_rect.bottom() + 0.01,
                "{label} @ {width} cat {cat_id}: resize_handle_rect {resize_rect:?} out of bounds for card {:?} / scroll {:?}",
                panel.card_rect,
                panel.scroll_rect
            );
            assert!(
                width_resize_rect.left() >= inner_right - 0.01
                    && width_resize_rect.right() <= panel.card_rect.right() + 0.01
                    && width_resize_rect.bottom() <= corner_resize_rect.top() + 0.01,
                "{label} @ {width} cat {cat_id}: width_resize_handle_rect {width_resize_rect:?} out of bounds for card {:?}",
                panel.card_rect
            );
            assert!(
                corner_resize_rect.left() >= inner_right - 0.01
                    && corner_resize_rect.top() >= panel.scroll_rect.bottom() - 0.01
                    && corner_resize_rect.right() <= panel.card_rect.right() + 0.01
                    && corner_resize_rect.bottom() <= panel.card_rect.bottom() + 0.01,
                "{label} @ {width} cat {cat_id}: corner_resize_handle_rect {corner_resize_rect:?} out of bounds for card {:?}",
                panel.card_rect
            );

            for &(todo_id, ref row) in &panel.todo_rows {
                assert!(
                    row.row_rect.right() <= inner_right + 0.01,
                    "{label} @ {width} cat {cat_id} todo {todo_id}: row_rect {} exceeds {inner_right}",
                    row.row_rect.right()
                );
                assert!(
                    row.delete_rect.right() <= inner_right + 0.01,
                    "{label} @ {width} cat {cat_id} todo {todo_id}: delete_rect {} exceeds {inner_right}",
                    row.delete_rect.right()
                );
                assert!(
                    row.edit_rect.right() < row.delete_rect.left(),
                    "{label} @ {width} cat {cat_id} todo {todo_id}: edit_rect {} overlaps delete_rect {}",
                    row.edit_rect.right(),
                    row.delete_rect.left()
                );
                assert!(
                    row.priority_rect.right() < row.edit_rect.left(),
                    "{label} @ {width} cat {cat_id} todo {todo_id}: priority_rect {} overlaps edit_rect {}",
                    row.priority_rect.right(),
                    row.edit_rect.left()
                );
                assert!(
                    row.title_rect.right() < row.priority_rect.left(),
                    "{label} @ {width} cat {cat_id} todo {todo_id}: title_rect {} overlaps priority_rect {}",
                    row.title_rect.right(),
                    row.priority_rect.left()
                );
            }
        }
    };

    for count in [1usize, 2, 5] {
        let mut db = MemoryDb::open_in_memory().unwrap();
        let mut first_id = 0;
        for i in 0..count {
            let id = db.add_category(&format!("Category {}", i + 1)).unwrap();
            if i == 0 {
                first_id = id;
            }
            db.add_in_category(
                "A long task description with many words that wraps across multiple lines inside the card",
                id,
            )
            .unwrap();
            db.add_in_category(
                "SupercalifragilisticexpialidociousLongUnbrokenWordThatShouldStayClippedInsideTitleRect",
                id,
            )
            .unwrap();
            let sub_id = db
                .add_in_category(
                    "LongParentTodoHeadingWithManyWordsThatShouldWrapCleanlyWithoutClipping",
                    id,
                )
                .unwrap();
            let sub_child_id = db
                .add_in_category(
                    "IndentedSubTodoItemWithALongDescriptionThatShouldAlsoStayInsideCardWidth",
                    id,
                )
                .unwrap();
            db.move_todo_to(sub_child_id, id, Some(sub_id), 0).unwrap();
        }

        let mut app = ScriviApp::new(
            db,
            Box::new(MockPlatform {
                state: Rc::new(RefCell::new(MockPlatformState::default())),
            }),
            None,
        );
        let mut h = TestHarness::new(760.0, 600.0);
        pump_unpinned(&mut h, &mut app);

        let draft_input = app.snapshot().category_panels[&first_id].todo_input_rect;
        h.replace_text(
            &mut app,
            draft_input,
            "Line one\nLine two with trailing spaces     ",
        );

        for width in widths {
            h.resize(&mut app, width, 600.0);
            assert_within_window(&app, width, &format!("{count} categories"));
        }
    }

    // EditTodo modal fits inside both 760x600 and narrow 400x600 viewports
    let mut db = MemoryDb::open_in_memory().unwrap();
    let cat_id = db.add_category("Life").unwrap();
    db.add_in_category("Task to edit", cat_id).unwrap();
    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(760.0, 600.0);
    pump_unpinned(&mut h, &mut app);

    let edit_rect = app.snapshot().category_panels[&cat_id].todo_rows[0]
        .1
        .edit_rect;
    h.click(&mut app, edit_rect.center());
    for width in [760.0_f32, 400.0] {
        h.resize(&mut app, width, 600.0);
        let modal_rect = app.snapshot().modal_rect.expect("EditTodo modal missing");
        assert!(
            modal_rect.left() >= -0.01 && modal_rect.right() <= width + 0.01,
            "EditTodo modal @ {width} overflows viewport: {modal_rect:?}"
        );
    }
}

#[test]
fn test_pinned_category_stack_layout() {
    for (count, avail, min_h) in [
        (1usize, vec2(360.0, 300.0), 240.0),
        (4usize, vec2(360.0, 300.0), 240.0),
        (4usize, vec2(740.0, 520.0), 240.0),
    ] {
        let stack = compute_pinned_category_stack(count, avail, min_h, GRID_GAP);
        assert_eq!(stack.columns, 1);
        assert_eq!(stack.rows, count.max(1));
        assert_eq!(stack.rects.len(), count);
        let expected_h = avail.y.max(min_h);
        assert_eq!(stack.rects[0], Rect::from_min_size(Pos2::ZERO, vec2(avail.x, expected_h)));
        if count > 1 {
            assert_eq!(
                stack.rects[1],
                Rect::from_min_size(pos2(0.0, expected_h + GRID_GAP), vec2(avail.x, expected_h))
            );
        }
        let expected_content = (count as f32) * expected_h + (count as f32 - 1.0) * GRID_GAP;
        assert!((stack.content_height - expected_content).abs() < 0.01);
    }
}

#[test]
fn test_pinned_mode_collapses_app_and_shows_single_scrollable_category() {
    let mut db = MemoryDb::open_in_memory().unwrap();
    let life_id = db.add_category("Life").unwrap();
    let work_id = db.add_category("Work").unwrap();
    let _home_id = db.add_category("Home").unwrap();
    let _other_id = db.add_category("Other").unwrap();
    let task_id = db.add_in_category("Pinned task", life_id).unwrap();
    db.add_in_category("Second cat task", work_id).unwrap();

    let state = Rc::new(RefCell::new(MockPlatformState::default()));
    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: state.clone(),
        }),
        None,
    );
    let mut h = TestHarness::new(PINNED_WINDOW_WIDTH, PINNED_WINDOW_HEIGHT);
    h.pump(&mut app);

    // Starts pinned and collapsed with only the first category visible
    assert!(app.is_pinned());
    assert!(state.borrow().pinned);
    assert_eq!(app.outer_scroll_offset(), 0.0);

    let snap = app.snapshot();
    assert!(snap.pin_rect.is_some());
    assert!(snap.settings_rect.is_none());
    assert!(snap.new_cat_emoji_rect.is_none());
    assert!(snap.new_cat_input_rect.is_none());
    assert!(snap.new_cat_add_rect.is_none());

    let outer = snap.outer_scroll_rect;
    let life_panel = &snap.category_panels[&life_id];
    let work_panel = &snap.category_panels[&work_id];
    assert!(
        (life_panel.card_rect.top() - outer.top()).abs() < 1.0,
        "first category does not start at top of pinned scroll area"
    );
    assert!(
        (life_panel.card_rect.bottom() - outer.bottom()).abs() < 1.0,
        "first category does not fill pinned scroll area height"
    );
    assert!(
        life_panel.card_rect.right() <= PINNED_WINDOW_WIDTH - 8.0 + 0.01,
        "first category exceeds pinned window right margin"
    );
    assert!(
        work_panel.card_rect.top() >= outer.bottom() + GRID_GAP - 1.0,
        "second category should start below the visible pinned viewport"
    );

    // Can still interact with todos in the first category while pinned
    let todo_title = life_panel.todo_rows[0].1.title_rect;
    h.click(&mut app, todo_title.center());
    assert!(app.db().unwrap().todo(task_id).unwrap().done);

    // Scrolling down reveals the next category
    let scroll_point = app.snapshot().category_panels[&life_id].scroll_rect.center();
    for _ in 0..8 {
        h.scroll(&mut app, scroll_point, vec2(0.0, -80.0));
    }
    assert!(
        app.outer_scroll_offset() > 0.0,
        "pinned view did not scroll to subsequent categories"
    );
    let snap = app.snapshot();
    let outer = snap.outer_scroll_rect;
    let work_rect = snap.category_panels[&work_id].card_rect;
    assert!(
        work_rect.top() < outer.bottom() && work_rect.bottom() > outer.top(),
        "second category did not scroll into pinned viewport: work={work_rect:?}, outer={outer:?}"
    );

    // Unpin restores full header and multi-column layout
    let pin_rect = app.snapshot().pin_rect.unwrap();
    h.click(&mut app, pin_rect.center());
    assert!(!app.is_pinned());
    assert!(!state.borrow().pinned);
    h.resize(&mut app, 760.0, 600.0);

    let snap = app.snapshot();
    assert!(snap.settings_rect.is_some());
    assert!(snap.new_cat_emoji_rect.is_some());
    assert!(snap.new_cat_input_rect.is_some());
    assert!(snap.new_cat_add_rect.is_some());
    let life_restored = snap.category_panels[&life_id].card_rect;
    let work_restored = snap.category_panels[&work_id].card_rect;
    assert!((life_restored.top() - work_restored.top()).abs() < 1.0);
    assert!(work_restored.left() > life_restored.right());

    // Scrolling while unpinned and re-pinning resets outer scroll to first category and collapses again
    app.set_outer_scroll_offset_for_test(100.0);
    h.pump(&mut app);
    let pin_rect = app.snapshot().pin_rect.unwrap();
    h.click(&mut app, pin_rect.center());
    assert!(app.is_pinned());
    assert!(state.borrow().pinned);
    assert_eq!(app.outer_scroll_offset(), 0.0);

    h.resize(&mut app, PINNED_WINDOW_WIDTH, PINNED_WINDOW_HEIGHT);
    let snap = app.snapshot();
    assert!(snap.settings_rect.is_none());
    assert!(snap.new_cat_add_rect.is_none());
    let outer = snap.outer_scroll_rect;
    assert!((snap.category_panels[&life_id].card_rect.top() - outer.top()).abs() < 1.0);
    assert!(snap.category_panels[&work_id].card_rect.top() >= outer.bottom() + GRID_GAP - 1.0);
}

#[test]
fn test_startup_pin_failure_leaves_app_unpinned() {
    let state = Rc::new(RefCell::new(MockPlatformState {
        fail_pin: true,
        ..Default::default()
    }));
    let mut app = new_app(Box::new(MockPlatform {
        state: state.clone(),
    }));
    let mut h = TestHarness::new(760.0, 600.0);
    h.pump(&mut app);

    assert!(!app.is_pinned());
    assert!(!state.borrow().pinned);
    assert_eq!(app.active_modal_title(), Some("Error"));
    let ok_rect = find_modal_button(&app, "OK");
    h.click(&mut app, ok_rect.center());

    assert!(app.active_modal_title().is_none());
    assert!(!app.is_pinned());
    assert!(app.snapshot().settings_rect.is_some());

    state.borrow_mut().fail_pin = false;
    let pin_rect = app.snapshot().pin_rect.unwrap();
    h.click(&mut app, pin_rect.center());
    assert!(app.is_pinned());
    assert!(state.borrow().pinned);
}

#[test]
fn test_subitem_lifecycle_and_nesting() {
    let mut db = MemoryDb::open_in_memory().unwrap();
    let life_id = db.add_category("Life").unwrap();
    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(760.0, 600.0);
    pump_unpinned(&mut h, &mut app);

    // Add normal items via the single input (using '+' and Enter)
    let panel = app.snapshot().category_panels[&life_id].clone();
    h.replace_text(&mut app, panel.todo_input_rect, "To buy");
    let panel = app.snapshot().category_panels[&life_id].clone();
    h.click(&mut app, panel.todo_add_rect.center());

    let panel = app.snapshot().category_panels[&life_id].clone();
    h.replace_text(&mut app, panel.todo_input_rect, "Milk");
    h.press_enter(&mut app);

    let panel = app.snapshot().category_panels[&life_id].clone();
    h.replace_text(&mut app, panel.todo_input_rect, "Eggs");
    let panel = app.snapshot().category_panels[&life_id].clone();
    h.click(&mut app, panel.todo_add_rect.center());

    let top = app.db().unwrap().list_category_todos(life_id);
    assert_eq!(top.len(), 3);
    let buy_id = top[0].id;
    let milk_id = top[1].id;
    let eggs_id = top[2].id;
    assert_eq!(app.todo_draft(life_id), "");

    // Drag "Milk" onto "To buy" -> becomes an indented sub-item
    let panel = &app.snapshot().category_panels[&life_id];
    let milk_handle = panel.todo_rows[1].1.handle_rect.center();
    let buy_center = panel.todo_rows[0].1.row_rect.center();
    h.drag(&mut app, milk_handle, buy_center);

    // Drag "Eggs" indented right below "Milk" -> nests under "To buy" as well
    let panel = &app.snapshot().category_panels[&life_id];
    let eggs_handle = panel.todo_rows[2].1.handle_rect.center();
    let milk_rect = panel.todo_rows[1].1.row_rect;
    let nest_x = panel.scroll_rect.left() + SUBTODO_INDENT + 12.0;
    h.drag(&mut app, eggs_handle, pos2(nest_x, milk_rect.bottom() + 2.0));

    let children = app.db().unwrap().list_subtodos(buy_id);
    assert_eq!(
        children.iter().map(|t| t.title.as_str()).collect::<Vec<_>>(),
        vec!["Milk", "Eggs"]
    );

    let panel = app.snapshot().category_panels[&life_id].clone();
    assert_eq!(panel.todo_rows.len(), 3);
    let buy_row = &panel.todo_rows[0].1;
    let milk_row = &panel.todo_rows[1].1;
    let eggs_row = &panel.todo_rows[2].1;
    assert!(buy_row.has_children && buy_row.indent == 0.0);
    assert!(!milk_row.has_children && milk_row.indent > 0.0 && milk_row.parent_id == Some(buy_id));
    assert!(!eggs_row.has_children && eggs_row.indent > 0.0 && eggs_row.parent_id == Some(buy_id));
    assert!(milk_row.handle_rect.left() > buy_row.handle_rect.left());
    assert!(eggs_row.handle_rect.left() > buy_row.handle_rect.left());

    // Check parent -> checks all nested sub-items
    h.click(&mut app, buy_row.checkbox_rect.center());
    assert!(app.db().unwrap().todo(buy_id).unwrap().done);
    assert!(app.db().unwrap().todo(milk_id).unwrap().done);
    assert!(app.db().unwrap().todo(eggs_id).unwrap().done);

    // Uncheck one child -> unchecks parent while sibling stays done; re-check -> re-checks
    let milk_check = app.snapshot().category_panels[&life_id].todo_rows[1]
        .1
        .checkbox_rect;
    h.click(&mut app, milk_check.center());
    assert!(!app.db().unwrap().todo(buy_id).unwrap().done);
    assert!(!app.db().unwrap().todo(milk_id).unwrap().done);
    assert!(app.db().unwrap().todo(eggs_id).unwrap().done);

    h.click(&mut app, milk_check.center());
    assert!(app.db().unwrap().todo(buy_id).unwrap().done);

    // Dragging an unchecked todo into a checked parent automatically unchecks the parent
    let panel = app.snapshot().category_panels[&life_id].clone();
    h.replace_text(&mut app, panel.todo_input_rect, "Bread");
    h.press_enter(&mut app);
    let panel = &app.snapshot().category_panels[&life_id];
    let bread_handle = panel.todo_rows[3].1.handle_rect.center();
    let buy_center = panel.todo_rows[0].1.row_rect.center();
    h.drag(&mut app, bread_handle, buy_center);
    assert!(!app.db().unwrap().todo(buy_id).unwrap().done);
    assert_eq!(app.db().unwrap().list_subtodos(buy_id).len(), 3);

    // Edit parent via edit button -> "Edit todo" modal
    let edit_rect = app.snapshot().category_panels[&life_id].todo_rows[0]
        .1
        .edit_rect;
    h.click(&mut app, edit_rect.center());
    assert_eq!(app.active_modal_title(), Some("Edit todo"));
    let modal_input = app.snapshot().modal_input_rect.unwrap();
    h.replace_text(&mut app, modal_input, "Groceries");
    let save_btn = find_modal_button(&app, "Save");
    h.click(&mut app, save_btn.center());
    assert!(app.active_modal_title().is_none());
    assert_eq!(app.db().unwrap().todo(buy_id).unwrap().title, "Groceries");

    // Add a standalone item "Solo"
    let panel = app.snapshot().category_panels[&life_id].clone();
    h.replace_text(&mut app, panel.todo_input_rect, "Solo");
    h.press_enter(&mut app);

    // Deleting a todo with sub-items asks for confirmation; No preserves, Yes deletes all
    let del_groceries = app.snapshot().category_panels[&life_id].todo_rows[0]
        .1
        .delete_rect;
    h.click(&mut app, del_groceries.center());
    assert_eq!(app.active_modal_title(), Some("Delete todo?"));
    let no_btn = find_modal_button(&app, "No");
    h.click(&mut app, no_btn.center());
    assert!(app.db().unwrap().todo(buy_id).is_some());
    assert_eq!(app.db().unwrap().list_subtodos(buy_id).len(), 3);

    let del_groceries = app.snapshot().category_panels[&life_id].todo_rows[0]
        .1
        .delete_rect;
    h.click(&mut app, del_groceries.center());
    let yes_btn = find_modal_button(&app, "Yes");
    h.click(&mut app, yes_btn.center());
    assert!(app.db().unwrap().todo(buy_id).is_none());
    assert!(app.db().unwrap().todo(milk_id).is_none());
    assert!(app.db().unwrap().todo(eggs_id).is_none());

    // Deleting a todo with no sub-items succeeds immediately without confirmation
    let del_solo = app.snapshot().category_panels[&life_id].todo_rows[0]
        .1
        .delete_rect;
    h.click(&mut app, del_solo.center());
    assert!(app.active_modal_title().is_none());
    assert!(app.db().unwrap().list().is_empty());
}

#[test]
fn test_drag_subitems_depth_and_moves() {
    let mut db = MemoryDb::open_in_memory().unwrap();
    let life_id = db.add_category("Life").unwrap();
    let work_id = db.add_category("Work").unwrap();
    let call_id = db.add_in_category("Call mom", life_id).unwrap();
    let buy_id = db.add_in_category("To buy", life_id).unwrap();
    let milk_id = db.add_in_category("Milk", life_id).unwrap();
    let eggs_id = db.add_in_category("Eggs", life_id).unwrap();
    db.move_todo_to(milk_id, life_id, Some(buy_id), 0).unwrap();
    db.move_todo_to(eggs_id, life_id, Some(buy_id), 1).unwrap();
    db.add_in_category("Walk", life_id).unwrap();
    let extra_id = db.add_in_category("Extra", life_id).unwrap();

    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(1000.0, 600.0);
    pump_unpinned(&mut h, &mut app);

    let child_titles = |app: &ScriviApp, parent_id: i64| -> Vec<String> {
        app.db()
            .unwrap()
            .list_subtodos(parent_id)
            .into_iter()
            .map(|t| t.title)
            .collect()
    };
    let top_titles = |app: &ScriviApp, cat_id: i64| -> Vec<String> {
        app.db()
            .unwrap()
            .list_category_todos(cat_id)
            .into_iter()
            .map(|t| t.title)
            .collect()
    };

    // Drag "Walk" onto the middle of "To buy" -> nests at end of "To buy"
    let panel = &app.snapshot().category_panels[&life_id];
    let walk_handle = panel.todo_rows[4].1.handle_rect.center();
    let buy_center = panel.todo_rows[1].1.row_rect.center();
    h.drag(&mut app, walk_handle, buy_center);
    assert_eq!(child_titles(&app, buy_id), vec!["Milk", "Eggs", "Walk"]);
    assert_eq!(top_titles(&app, life_id), vec!["Call mom", "To buy", "Extra"]);

    // Drag "Walk" above "Milk" inside "To buy"
    let panel = &app.snapshot().category_panels[&life_id];
    let walk_handle = panel.todo_rows[4].1.handle_rect.center();
    let milk_rect = panel.todo_rows[2].1.row_rect;
    h.drag(
        &mut app,
        walk_handle,
        pos2(milk_rect.center().x, milk_rect.top() + 2.0),
    );
    assert_eq!(child_titles(&app, buy_id), vec!["Walk", "Milk", "Eggs"]);

    // Max depth = 1: dragging "Extra" onto sub-item "Milk" inserts as sibling under "To buy" (never depth 2)
    let panel = &app.snapshot().category_panels[&life_id];
    let extra_handle = panel.todo_rows[5].1.handle_rect.center();
    let milk_center = panel.todo_rows[3].1.row_rect.center();
    h.drag(&mut app, extra_handle, milk_center);
    assert_eq!(app.db().unwrap().todo(extra_id).unwrap().parent_id, Some(buy_id));
    assert!(app.db().unwrap().list_subtodos(milk_id).is_empty());
    assert_eq!(child_titles(&app, buy_id), vec!["Walk", "Milk", "Extra", "Eggs"]);

    // Drag "Extra" back to the bottom of the card (empty area, indented) -> lands at top level
    let panel = &app.snapshot().category_panels[&life_id];
    let extra_handle = panel.todo_rows[4].1.handle_rect.center();
    let empty_bottom = pos2(
        panel.scroll_rect.left() + SUBTODO_INDENT + 12.0,
        panel.scroll_rect.bottom() - 8.0,
    );
    h.drag(&mut app, extra_handle, empty_bottom);
    assert_eq!(app.db().unwrap().todo(extra_id).unwrap().parent_id, None);
    assert_eq!(top_titles(&app, life_id), vec!["Call mom", "To buy", "Extra"]);

    // Max depth = 1: dragging parent "To buy" onto "Call mom"'s middle band reorders at top level without nesting
    let panel = &app.snapshot().category_panels[&life_id];
    let buy_handle = panel.todo_rows[1].1.handle_rect.center();
    let call_rect = panel.todo_rows[0].1.row_rect;
    h.drag(
        &mut app,
        buy_handle,
        pos2(call_rect.center().x, call_rect.top() + call_rect.height() * 0.4),
    );
    assert_eq!(app.db().unwrap().todo(buy_id).unwrap().parent_id, None);
    assert_eq!(top_titles(&app, life_id), vec!["To buy", "Call mom", "Extra"]);

    // Move "To buy" back after "Call mom" for the remaining checks
    let panel = &app.snapshot().category_panels[&life_id];
    let buy_handle = panel.todo_rows[0].1.handle_rect.center();
    let call_rect = panel.todo_rows[4].1.row_rect;
    let scroll_left = panel.scroll_rect.left();
    h.drag(
        &mut app,
        buy_handle,
        pos2(scroll_left + 10.0, call_rect.bottom() - 2.0),
    );
    assert_eq!(top_titles(&app, life_id), vec!["Call mom", "To buy", "Extra"]);

    // Drag "Milk" above "To buy" -> un-nests to top level before "To buy"
    let panel = &app.snapshot().category_panels[&life_id];
    let milk_handle = panel.todo_rows[3].1.handle_rect.center();
    let buy_rect = panel.todo_rows[1].1.row_rect;
    let scroll_left = panel.scroll_rect.left();
    h.drag(
        &mut app,
        milk_handle,
        pos2(scroll_left + 10.0, buy_rect.top() + 2.0),
    );
    assert_eq!(
        top_titles(&app, life_id),
        vec!["Call mom", "Milk", "To buy", "Extra"]
    );
    assert_eq!(child_titles(&app, buy_id), vec!["Walk", "Eggs"]);

    // Drag "Eggs" below "To buy"'s last child, un-indented -> un-nests after "To buy"
    let panel = &app.snapshot().category_panels[&life_id];
    let eggs_handle = panel.todo_rows[4].1.handle_rect.center();
    let walk_rect = panel.todo_rows[3].1.row_rect;
    let scroll_left = panel.scroll_rect.left();
    h.drag(
        &mut app,
        eggs_handle,
        pos2(scroll_left + 10.0, walk_rect.bottom() - 2.0),
    );
    assert_eq!(
        top_titles(&app, life_id),
        vec!["Call mom", "Milk", "To buy", "Eggs", "Extra"]
    );
    assert_eq!(child_titles(&app, buy_id), vec!["Walk"]);

    // Once "To buy" has no children left, it can itself be nested under another todo
    let panel = &app.snapshot().category_panels[&life_id];
    let walk_handle = panel.todo_rows[3].1.handle_rect.center();
    let buy_bottom = panel.todo_rows[2].1.row_rect.bottom();
    let scroll_left = panel.scroll_rect.left();
    h.drag(
        &mut app,
        walk_handle,
        pos2(scroll_left + 10.0, buy_bottom + 2.0),
    );
    assert!(!app.db().unwrap().has_children(buy_id));
    let panel = &app.snapshot().category_panels[&life_id];
    let buy_row_idx = panel
        .todo_rows
        .iter()
        .position(|(id, _)| *id == buy_id)
        .unwrap();
    let buy_handle = panel.todo_rows[buy_row_idx].1.handle_rect.center();
    let call_center = panel.todo_rows[0].1.row_rect.center();
    h.drag(&mut app, buy_handle, call_center);
    assert_eq!(app.db().unwrap().todo(buy_id).unwrap().parent_id, Some(call_id));

    // Un-nest "To buy" and re-nest "Walk" under "To buy", then move "To buy" onto empty "Work" card
    let panel = &app.snapshot().category_panels[&life_id];
    let buy_row_idx = panel
        .todo_rows
        .iter()
        .position(|(id, _)| *id == buy_id)
        .unwrap();
    let buy_handle = panel.todo_rows[buy_row_idx].1.handle_rect.center();
    let first_top = panel.todo_rows[0].1.row_rect.top();
    let scroll_left = panel.scroll_rect.left();
    h.drag(
        &mut app,
        buy_handle,
        pos2(scroll_left + 10.0, first_top + 2.0),
    );
    let panel = &app.snapshot().category_panels[&life_id];
    let walk_row_idx = panel
        .todo_rows
        .iter()
        .position(|(id, _)| *id != buy_id && app.db().unwrap().todo(*id).unwrap().title == "Walk")
        .unwrap();
    let walk_handle = panel.todo_rows[walk_row_idx].1.handle_rect.center();
    let buy_center = panel.todo_rows[0].1.row_rect.center();
    h.drag(&mut app, walk_handle, buy_center);
    assert_eq!(child_titles(&app, buy_id), vec!["Walk"]);

    let life_panel = &app.snapshot().category_panels[&life_id];
    let work_card = app.snapshot().category_panels[&work_id].card_rect;
    let buy_handle = life_panel.todo_rows[0].1.handle_rect.center();
    h.drag(&mut app, buy_handle, work_card.center());
    assert_eq!(
        top_titles(&app, life_id),
        vec!["Call mom", "Milk", "Eggs", "Extra"]
    );
    assert_eq!(top_titles(&app, work_id), vec!["To buy"]);
    assert_eq!(child_titles(&app, buy_id), vec!["Walk"]);
    let walk = app
        .db()
        .unwrap()
        .list_subtodos(buy_id)
        .into_iter()
        .next()
        .unwrap();
    assert_eq!(walk.category_id, work_id);
    assert_eq!(walk.parent_id, Some(buy_id));
}

#[test]
fn test_category_height_resize_drag_reset_and_persistence() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("todos.sqlite");
    let mut db = MemoryDb::open(&db_path).unwrap();
    let life_id = db.add_category("Life").unwrap();
    let work_id = db.add_category("Work").unwrap();
    let home_id = db.add_category("Home").unwrap();

    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(760.0, 600.0);
    h.pump(&mut app);

    // Pinned mode hides resize handles
    assert!(app.is_pinned());
    assert!(app.snapshot().category_panels[&life_id]
        .resize_handle_rect
        .is_none());

    // Unpin to enter multi-column grid mode
    pump_unpinned(&mut h, &mut app);
    assert!(!app.is_pinned());

    let life_panel = app.snapshot().category_panels[&life_id].clone();
    let home_panel = app.snapshot().category_panels[&home_id].clone();
    let initial_height = life_panel.card_rect.height();
    let initial_outer_height = app.snapshot().outer_content_height;
    let resize_handle = life_panel
        .resize_handle_rect
        .expect("unpinned category should have a bottom resize handle");

    // Hovering the bottom resize handle uses a vertical resize cursor
    h.hover(&mut app, resize_handle.center());
    assert_eq!(app.last_cursor_icon(), CursorIcon::ResizeVertical);

    // Dragging the handle downward extends the card, persists in SQLite, and pushes row 2 down
    let drag_delta = 140.0;
    h.drag(
        &mut app,
        resize_handle.center(),
        resize_handle.center() + vec2(0.0, drag_delta),
    );
    h.pump(&mut app);

    let persisted_height = app
        .db()
        .unwrap()
        .category(life_id)
        .unwrap()
        .height
        .expect("drag resize should persist category height");
    assert!(
        (persisted_height as f32 - (initial_height + drag_delta)).abs() <= 2.0,
        "expected ~{}, got {persisted_height}",
        initial_height + drag_delta
    );

    let life_after = app.snapshot().category_panels[&life_id].card_rect;
    let work_after = app.snapshot().category_panels[&work_id].card_rect;
    let home_after = app.snapshot().category_panels[&home_id].card_rect;
    assert!((life_after.height() - persisted_height as f32).abs() < 0.5);
    assert!((work_after.height() - initial_height).abs() < 0.5);
    assert!(
        home_after.top() >= life_after.bottom() + GRID_GAP - 0.5,
        "row 2 card {:?} overlaps extended row 1 card {:?}",
        home_after,
        life_after
    );
    assert!(home_after.top() > home_panel.card_rect.top());
    assert!(app.snapshot().outer_content_height > initial_outer_height);

    // Reopening from disk preserves the custom category height
    drop(app);
    let reopened = MemoryDb::open(&db_path).unwrap();
    assert_eq!(
        reopened.category(life_id).unwrap().height,
        Some(persisted_height)
    );
    let mut app = ScriviApp::new(
        reopened,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h2 = TestHarness::new(760.0, 600.0);
    pump_unpinned(&mut h2, &mut app);
    assert!(
        (app.snapshot().category_panels[&life_id].card_rect.height() - persisted_height as f32)
            .abs()
            < 0.5
    );

    // Dragging far upward clamps height to CELL_MIN_HEIGHT
    let handle = app.snapshot().category_panels[&life_id]
        .resize_handle_rect
        .unwrap();
    h2.drag(&mut app, handle.center(), handle.center() - vec2(0.0, 400.0));
    h2.pump(&mut app);
    assert_eq!(
        app.db().unwrap().category(life_id).unwrap().height,
        Some(CELL_MIN_HEIGHT as i64)
    );
    assert!(
        (app.snapshot().category_panels[&life_id].card_rect.height() - CELL_MIN_HEIGHT).abs()
            < 0.5
    );

    // Extend again so we can test failed reset and successful double-click reset
    let handle = app.snapshot().category_panels[&life_id]
        .resize_handle_rect
        .unwrap();
    h2.drag(&mut app, handle.center(), handle.center() + vec2(0.0, 110.0));
    h2.pump(&mut app);
    let extended_height = app.db().unwrap().category(life_id).unwrap().height.unwrap();
    assert!(extended_height > CELL_MIN_HEIGHT as i64);

    // Failed DB update surfaces Error modal and preserves previous height
    app.db()
        .unwrap()
        .exec_sql_for_test(
            "CREATE TRIGGER prevent_height_reset BEFORE UPDATE OF height ON categories
             BEGIN SELECT RAISE(ABORT, 'height update blocked'); END;",
        )
        .unwrap();
    let handle = app.snapshot().category_panels[&life_id]
        .resize_handle_rect
        .unwrap();
    h2.advance_time(1.0);
    h2.click(&mut app, handle.center());
    h2.click(&mut app, handle.center());
    assert_eq!(app.active_modal_title(), Some("Error"));
    assert_eq!(
        app.db().unwrap().category(life_id).unwrap().height,
        Some(extended_height)
    );
    let ok_rect = find_modal_button(&app, "OK");
    h2.click(&mut app, ok_rect.center());
    app.db()
        .unwrap()
        .exec_sql_for_test("DROP TRIGGER prevent_height_reset;")
        .unwrap();

    // Double-clicking the handle resets height to None and restores default height
    let handle = app.snapshot().category_panels[&life_id]
        .resize_handle_rect
        .unwrap();
    h2.advance_time(1.0);
    h2.click(&mut app, handle.center());
    h2.click(&mut app, handle.center());
    assert_eq!(app.db().unwrap().category(life_id).unwrap().height, None);
    assert!(
        (app.snapshot().category_panels[&life_id].card_rect.height() - initial_height).abs() < 0.5
    );
}

#[test]
fn test_category_width_and_corner_resize_drag_reset_and_persistence() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("todos.sqlite");
    let mut db = MemoryDb::open(&db_path).unwrap();
    let life_id = db.add_category("Life").unwrap();
    let work_id = db.add_category("Work").unwrap();
    let home_id = db.add_category("Home").unwrap();

    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(1200.0, 600.0);
    h.pump(&mut app);

    // Pinned mode hides right and corner resize handles as well
    assert!(app.is_pinned());
    assert!(app.snapshot().category_panels[&life_id]
        .width_resize_handle_rect
        .is_none());
    assert!(app.snapshot().category_panels[&life_id]
        .corner_resize_handle_rect
        .is_none());

    // Unpin to enter 3-column grid mode
    pump_unpinned(&mut h, &mut app);
    assert!(!app.is_pinned());

    let life_panel = app.snapshot().category_panels[&life_id].clone();
    let home_panel = app.snapshot().category_panels[&home_id].clone();
    assert!((life_panel.card_rect.top() - home_panel.card_rect.top()).abs() < 0.5);
    let initial_width = life_panel.card_rect.width();
    let initial_height = life_panel.card_rect.height();
    let width_handle = life_panel
        .width_resize_handle_rect
        .expect("unpinned category should have a right resize handle");

    // Hovering the right resize handle uses a horizontal resize cursor
    h.hover(&mut app, width_handle.center());
    assert_eq!(app.last_cursor_icon(), CursorIcon::ResizeHorizontal);

    // Stretching Life past the 3-column threshold widens Life, persists width, and wraps Home to row 2
    let target_width = 580.0_f32;
    let drag_dx = target_width - initial_width;
    h.drag(
        &mut app,
        width_handle.center(),
        width_handle.center() + vec2(drag_dx, 0.0),
    );
    h.pump(&mut app);

    let persisted_width = app
        .db()
        .unwrap()
        .category(life_id)
        .unwrap()
        .width
        .expect("horizontal drag resize should persist category width");
    assert!(
        (persisted_width as f32 - target_width).abs() <= 2.0,
        "expected ~{target_width}, got {persisted_width}"
    );

    let life_after = app.snapshot().category_panels[&life_id].card_rect;
    let work_after = app.snapshot().category_panels[&work_id].card_rect;
    let home_after = app.snapshot().category_panels[&home_id].card_rect;
    let outer_right = app.snapshot().outer_scroll_rect.right();
    assert!((life_after.width() - persisted_width as f32).abs() < 0.5);
    assert!(work_after.left() >= life_after.right() + GRID_GAP - 0.5);
    assert!((work_after.right() - outer_right).abs() < 0.5);
    assert!(work_after.width() >= CELL_MIN_WIDTH - 0.5);
    assert!(home_after.top() >= life_after.bottom() + GRID_GAP - 0.5);

    // Reopening from disk preserves the custom category width
    drop(app);
    let reopened = MemoryDb::open(&db_path).unwrap();
    assert_eq!(
        reopened.category(life_id).unwrap().width,
        Some(persisted_width)
    );
    let mut app = ScriviApp::new(
        reopened,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h2 = TestHarness::new(1200.0, 600.0);
    pump_unpinned(&mut h2, &mut app);
    assert!(
        (app.snapshot().category_panels[&life_id].card_rect.width() - persisted_width as f32)
            .abs()
            < 0.5
    );

    // Dragging far left clamps width to CELL_MIN_WIDTH
    let width_handle = app.snapshot().category_panels[&life_id]
        .width_resize_handle_rect
        .unwrap();
    h2.drag(&mut app, width_handle.center(), width_handle.center() - vec2(400.0, 0.0));
    h2.pump(&mut app);
    assert_eq!(
        app.db().unwrap().category(life_id).unwrap().width,
        Some(CELL_MIN_WIDTH as i64)
    );
    assert!(
        (app.snapshot().category_panels[&life_id].card_rect.width() - CELL_MIN_WIDTH).abs() < 0.5
    );

    // Stretch wider again and also give Life a custom height
    let width_handle = app.snapshot().category_panels[&life_id]
        .width_resize_handle_rect
        .unwrap();
    h2.drag(&mut app, width_handle.center(), width_handle.center() + vec2(140.0, 0.0));
    h2.pump(&mut app);
    let before_custom_height = app.snapshot().category_panels[&life_id].card_rect.height();
    let height_handle = app.snapshot().category_panels[&life_id]
        .resize_handle_rect
        .unwrap();
    h2.drag(&mut app, height_handle.center(), height_handle.center() + vec2(0.0, 80.0));
    h2.pump(&mut app);
    let custom_width = app.db().unwrap().category(life_id).unwrap().width.unwrap();
    let custom_height = app.db().unwrap().category(life_id).unwrap().height.unwrap();
    assert!(custom_width > CELL_MIN_WIDTH as i64);
    assert!(custom_height > before_custom_height as i64);

    // Failed DB update on width surfaces Error modal and preserves previous width
    app.db()
        .unwrap()
        .exec_sql_for_test(
            "CREATE TRIGGER prevent_width_reset BEFORE UPDATE OF width ON categories
             BEGIN SELECT RAISE(ABORT, 'width update blocked'); END;",
        )
        .unwrap();
    let width_handle = app.snapshot().category_panels[&life_id]
        .width_resize_handle_rect
        .unwrap();
    h2.advance_time(1.0);
    h2.click(&mut app, width_handle.center());
    h2.click(&mut app, width_handle.center());
    assert_eq!(app.active_modal_title(), Some("Error"));
    assert_eq!(
        app.db().unwrap().category(life_id).unwrap().width,
        Some(custom_width)
    );
    let ok_rect = find_modal_button(&app, "OK");
    h2.click(&mut app, ok_rect.center());
    app.db()
        .unwrap()
        .exec_sql_for_test("DROP TRIGGER prevent_width_reset;")
        .unwrap();

    // Double-clicking the right handle resets width to None while keeping custom height
    let width_handle = app.snapshot().category_panels[&life_id]
        .width_resize_handle_rect
        .unwrap();
    h2.advance_time(1.0);
    h2.click(&mut app, width_handle.center());
    h2.click(&mut app, width_handle.center());
    assert_eq!(app.db().unwrap().category(life_id).unwrap().width, None);
    assert_eq!(
        app.db().unwrap().category(life_id).unwrap().height,
        Some(custom_height)
    );

    // Hovering the bottom-right corner handle uses ResizeNwSe and dragging resizes both dimensions
    let corner_handle = app.snapshot().category_panels[&life_id]
        .corner_resize_handle_rect
        .expect("unpinned category should have a corner resize handle");
    h2.hover(&mut app, corner_handle.center());
    assert_eq!(app.last_cursor_icon(), CursorIcon::ResizeNwSe);

    let before_corner = app.snapshot().category_panels[&life_id].card_rect;
    h2.drag(
        &mut app,
        corner_handle.center(),
        corner_handle.center() + vec2(120.0, 90.0),
    );
    h2.pump(&mut app);
    let cat = app.db().unwrap().category(life_id).unwrap();
    let corner_w = cat.width.expect("corner drag should persist width");
    let corner_h = cat.height.expect("corner drag should persist height");
    assert!((corner_w as f32 - (before_corner.width() + 120.0)).abs() <= 2.0);
    assert!((corner_h as f32 - (before_corner.height() + 90.0)).abs() <= 2.0);

    // Double-clicking the corner handle resets both width and height to None
    let corner_handle = app.snapshot().category_panels[&life_id]
        .corner_resize_handle_rect
        .unwrap();
    h2.advance_time(1.0);
    h2.click(&mut app, corner_handle.center());
    h2.click(&mut app, corner_handle.center());
    let reset_cat = app.db().unwrap().category(life_id).unwrap();
    assert_eq!(reset_cat.width, None);
    assert_eq!(reset_cat.height, None);
    let reset_rect = app.snapshot().category_panels[&life_id].card_rect;
    assert!((reset_rect.width() - initial_width).abs() < 0.5);
    assert!((reset_rect.height() - initial_height).abs() < 0.5);
}

#[test]
fn test_textbox_padding_and_font_size() {
    let mut db = MemoryDb::open_in_memory().unwrap();
    let life_id = db.add_category("Life").unwrap();
    let todo_id = db.add_in_category("Readable todo item", life_id).unwrap();

    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(760.0, 600.0);
    pump_unpinned(&mut h, &mut app);

    // Theme applies larger body font size to egui's TextStyle::Body
    assert_eq!(
        h.ctx.style().text_styles[&egui::TextStyle::Body].size,
        FONT_SIZE_BODY
    );

    // New category single-line textbox reflects compact padding and aligns with emoji & Add button
    let snap = app.snapshot();
    let cat_emoji_rect = snap.new_cat_emoji_rect.unwrap();
    let cat_input_rect = snap.new_cat_input_rect.unwrap();
    let cat_add_rect = snap.new_cat_add_rect.unwrap();
    let item_spacing_x = h.ctx.style().spacing.item_spacing.x;
    let single_row_h = h.ctx.fonts(|f| f.row_height(&FontId::proportional(FONT_SIZE_BODY)));
    assert!(
        (cat_input_rect.height() - single_row_h).abs() < 0.5,
        "new category input height {} != FONT_SIZE_BODY row height {single_row_h}",
        cat_input_rect.height()
    );
    assert!(
        cat_input_rect.left() - cat_emoji_rect.right() + 0.01
            >= item_spacing_x + SINGLELINE_TEXTBOX_MARGIN.left as f32,
        "new category input missing left margin: {} vs {}",
        cat_input_rect.left() - cat_emoji_rect.right(),
        item_spacing_x + SINGLELINE_TEXTBOX_MARGIN.left as f32
    );
    let cat_outer_h = (cat_input_rect + SINGLELINE_TEXTBOX_MARGIN).height();
    assert!(
        cat_outer_h < 40.0,
        "new category input outer height ({cat_outer_h}) should be thinner than old 44px bar"
    );
    let expected_cat_bar_h = cat_outer_h.max(32.0);
    assert!(
        (cat_add_rect.height() - expected_cat_bar_h).abs() < 0.5,
        "Add button ({}) does not match compact category bar height ({expected_cat_bar_h})",
        cat_add_rect.height()
    );
    assert!(
        (cat_emoji_rect.height() - expected_cat_bar_h).abs() < 0.5,
        "Emoji button ({}) does not match compact category bar height ({expected_cat_bar_h})",
        cat_emoji_rect.height()
    );

    // Category multiline todo textbox starts thin at 1 row and grows on Shift+Enter
    let panel = &snap.category_panels[&life_id];
    assert!(
        panel.todo_input_rect.height() + 0.01 >= single_row_h
            && panel.todo_input_rect.height() < 2.0 * single_row_h,
        "todo input inner height should start at 1 row: {} vs single_row_h={single_row_h}",
        panel.todo_input_rect.height()
    );
    assert!(
        panel.todo_input_rect.left() - panel.card_rect.left() + 0.01
            >= 12.0 + MULTILINE_TEXTBOX_MARGIN.left as f32,
        "todo input missing left margin: {}",
        panel.todo_input_rect.left() - panel.card_rect.left()
    );
    let min_multiline_outer_h = single_row_h + MULTILINE_TEXTBOX_MARGIN.sum().y;
    assert!(
        min_multiline_outer_h < 36.0,
        "todo input outer height ({min_multiline_outer_h}) should be thinner than old 2-row box"
    );
    assert!(
        (panel.todo_add_rect.height() - min_multiline_outer_h.max(30.0)).abs() < 0.5,
        "todo add button height ({}) does not match compact 1-row input ({})",
        panel.todo_add_rect.height(),
        min_multiline_outer_h.max(30.0)
    );

    let todo_input_rect = panel.todo_input_rect;
    let initial_todo_input_h = todo_input_rect.height();
    h.replace_text(&mut app, todo_input_rect, "Line 1\nLine 2");
    let expanded_todo_input_h = app.snapshot().category_panels[&life_id]
        .todo_input_rect
        .height();
    assert!(
        expanded_todo_input_h >= 1.9 * single_row_h
            && expanded_todo_input_h > initial_todo_input_h,
        "Shift+Enter multiline todo input did not expand from {initial_todo_input_h} to >= 2 rows ({expanded_todo_input_h})"
    );

    // Todo title renders at FONT_SIZE_BODY
    let title_metrics = &app.snapshot().title_metrics[&todo_id];
    let expected_galley_h = h.ctx.fonts(|f| {
        f.layout_no_wrap(
            "Readable todo item".into(),
            FontId::proportional(FONT_SIZE_BODY),
            egui::Color32::WHITE,
        )
        .size()
        .y
    });
    assert!(
        (title_metrics.required_height - (expected_galley_h + 8.0)).abs() < 0.5,
        "todo title height {} did not match FONT_SIZE_BODY galley height {}",
        title_metrics.required_height,
        expected_galley_h + 8.0
    );
}

#[test]
fn test_todo_priority_highlight_toggle_and_persistence() {
    let dir = tempfile::tempdir().unwrap();
    let db_path = dir.path().join("todos.sqlite");
    let mut db = MemoryDb::open(&db_path).unwrap();
    let life_id = db.add_category("Life").unwrap();
    let parent_id = db.add_in_category("Parent task", life_id).unwrap();
    let child_id = db.add_in_category("Child task", life_id).unwrap();
    db.move_todo_to(child_id, life_id, Some(parent_id), 0)
        .unwrap();

    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h = TestHarness::new(760.0, 600.0);
    pump_unpinned(&mut h, &mut app);

    let row_by_id = |app: &ScriviApp, id: i64| {
        app.snapshot().category_panels[&life_id]
            .todo_rows
            .iter()
            .find(|(todo_id, _)| *todo_id == id)
            .unwrap()
            .1
            .clone()
    };

    // By default, items have no highlight
    let parent_row = row_by_id(&app, parent_id);
    let child_row = row_by_id(&app, child_id);
    assert!(!parent_row.high_priority);
    assert_eq!(parent_row.highlight_fill, None);
    assert!(!child_row.high_priority);
    assert_eq!(child_row.highlight_fill, None);
    assert!(parent_row.priority_rect.right() < parent_row.edit_rect.left());

    // Hovering the priority button shows pointing-hand cursor
    h.hover(&mut app, parent_row.priority_rect.center());
    assert_eq!(app.last_cursor_icon(), CursorIcon::PointingHand);

    // Clicking toggles highlight on for parent without affecting child
    h.click(&mut app, parent_row.priority_rect.center());
    let parent_row = row_by_id(&app, parent_id);
    let child_row = row_by_id(&app, child_id);
    assert!(app.db().unwrap().todo(parent_id).unwrap().high_priority);
    assert!(!app.db().unwrap().todo(child_id).unwrap().high_priority);
    assert!(parent_row.high_priority);
    assert_eq!(
        parent_row.highlight_fill,
        Some(priority_highlight_colors(DEFAULT_THEME).fill)
    );
    assert!(!child_row.high_priority);
    assert_eq!(child_row.highlight_fill, None);

    // Works independently on nested sub-item too
    h.click(&mut app, child_row.priority_rect.center());
    let child_row = row_by_id(&app, child_id);
    assert!(app.db().unwrap().todo(child_id).unwrap().high_priority);
    assert!(child_row.high_priority);
    assert_eq!(
        child_row.highlight_fill,
        Some(priority_highlight_colors(DEFAULT_THEME).fill)
    );

    // Reopening from disk preserves highlight state
    drop(app);
    let reopened = MemoryDb::open(&db_path).unwrap();
    assert!(reopened.todo(parent_id).unwrap().high_priority);
    assert!(reopened.todo(child_id).unwrap().high_priority);
    let mut app = ScriviApp::new(
        reopened,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    );
    let mut h2 = TestHarness::new(760.0, 600.0);
    h2.pump(&mut app);

    // Works in pinned mode as well
    assert!(app.is_pinned());
    let pinned_parent = row_by_id(&app, parent_id);
    assert!(pinned_parent.high_priority);
    assert_eq!(
        pinned_parent.highlight_fill,
        Some(priority_highlight_colors(DEFAULT_THEME).fill)
    );
    h2.click(&mut app, pinned_parent.priority_rect.center());
    assert!(!app.db().unwrap().todo(parent_id).unwrap().high_priority);
    let pinned_parent = row_by_id(&app, parent_id);
    assert!(!pinned_parent.high_priority);
    assert_eq!(pinned_parent.highlight_fill, None);

    // Unpin and switch app theme to Light -> highlight_fill updates to Light pastel red
    pump_unpinned(&mut h2, &mut app);
    let settings_rect = app.snapshot().settings_rect.unwrap();
    h2.click(&mut app, settings_rect.center());
    let combo_rect = app.snapshot().modal_theme_combo_rect.unwrap();
    h2.click(&mut app, combo_rect.center());
    let light_rect = app
        .snapshot()
        .modal_theme_items
        .iter()
        .find(|(t, _)| t == "Light")
        .unwrap()
        .1;
    h2.click(&mut app, light_rect.center());
    let close_rect = find_modal_button(&app, "Close");
    h2.click(&mut app, close_rect.center());

    let child_row = row_by_id(&app, child_id);
    assert_eq!(
        child_row.highlight_fill,
        Some(priority_highlight_colors("Light").fill)
    );

    // SQLite trigger blocking UPDATE OF high_priority surfaces Error modal and preserves state
    app.db()
        .unwrap()
        .exec_sql_for_test(
            "CREATE TRIGGER prevent_priority_ui BEFORE UPDATE OF high_priority ON todos
             BEGIN SELECT RAISE(ABORT, 'priority update blocked'); END;",
        )
        .unwrap();
    h2.click(&mut app, child_row.priority_rect.center());
    assert_eq!(app.active_modal_title(), Some("Error"));
    assert!(app.db().unwrap().todo(child_id).unwrap().high_priority);
    let ok_rect = find_modal_button(&app, "OK");
    h2.click(&mut app, ok_rect.center());
    app.db()
        .unwrap()
        .exec_sql_for_test("DROP TRIGGER prevent_priority_ui;")
        .unwrap();

    // Toggling child off restores no highlight
    let child_row = row_by_id(&app, child_id);
    h2.click(&mut app, child_row.priority_rect.center());
    let child_row = row_by_id(&app, child_id);
    assert!(!app.db().unwrap().todo(child_id).unwrap().high_priority);
    assert!(!child_row.high_priority);
    assert_eq!(child_row.highlight_fill, None);
}

#[test]
fn test_cloud_sync_settings_qr_and_merge() {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    };
    use std::thread;
    use std::time::{Duration, Instant};

    let stored_content = Arc::new(Mutex::new(String::new()));
    let stored_etag = Arc::new(Mutex::new(String::from("\"etag-1\"")));
    let stop = Arc::new(AtomicBool::new(false));

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();

    let srv_content = stored_content.clone();
    let srv_etag = stored_etag.clone();
    let srv_stop = stop.clone();

    let server_handle = thread::spawn(move || {
        while !srv_stop.load(Ordering::Relaxed) {
            match listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                    let mut reader = BufReader::new(stream.try_clone().unwrap());
                    let mut req_line = String::new();
                    if reader.read_line(&mut req_line).is_err() || req_line.is_empty() {
                        continue;
                    }
                    let mut parts = req_line.split_whitespace();
                    let method = parts.next().unwrap_or("");
                    let path = parts.next().unwrap_or("/");
                    let mut headers = Vec::new();
                    let mut content_length = 0usize;
                    loop {
                        let mut line = String::new();
                        if reader.read_line(&mut line).is_err() || line.trim().is_empty() {
                            break;
                        }
                        if let Some((k, v)) = line.split_once(':') {
                            if k.eq_ignore_ascii_case("content-length") {
                                content_length = v.trim().parse().unwrap_or(0);
                            }
                            headers.push((k.trim().to_string(), v.trim().to_string()));
                        }
                    }
                    let mut body_buf = vec![0u8; content_length];
                    if content_length > 0 {
                        let _ = reader.read_exact(&mut body_buf);
                    }
                    let req_body = String::from_utf8_lossy(&body_buf).to_string();
                    let (status, etag_hdr, resp_body) = match (method, path) {
                        ("POST", "/gists") => {
                            let parsed: serde_json::Value = serde_json::from_str(&req_body).unwrap();
                            let content = parsed["files"][scrivi::sync::SYNC_GIST_FILENAME]
                                ["content"]
                                .as_str()
                                .unwrap()
                                .to_string();
                            *srv_content.lock().unwrap() = content.clone();
                            let etag = srv_etag.lock().unwrap().clone();
                            let resp = serde_json::json!({
                                "id": "gist-ui-1",
                                "files": { scrivi::sync::SYNC_GIST_FILENAME: { "content": content } }
                            });
                            (201, Some(etag), resp.to_string())
                        }
                        ("GET", "/gists/gist-ui-1") => {
                            let cur_etag = srv_etag.lock().unwrap().clone();
                            let req_etag = headers
                                .iter()
                                .find(|(k, _)| k.eq_ignore_ascii_case("if-none-match"))
                                .map(|(_, v)| v.as_str());
                            if req_etag == Some(cur_etag.as_str()) {
                                (304, Some(cur_etag), String::new())
                            } else {
                                let content = srv_content.lock().unwrap().clone();
                                let resp = serde_json::json!({
                                    "id": "gist-ui-1",
                                    "files": { scrivi::sync::SYNC_GIST_FILENAME: { "content": content } }
                                });
                                (200, Some(cur_etag), resp.to_string())
                            }
                        }
                        ("PATCH", "/gists/gist-ui-1") => {
                            let parsed: serde_json::Value = serde_json::from_str(&req_body).unwrap();
                            let content = parsed["files"][scrivi::sync::SYNC_GIST_FILENAME]
                                ["content"]
                                .as_str()
                                .unwrap()
                                .to_string();
                            *srv_content.lock().unwrap() = content.clone();
                            *srv_etag.lock().unwrap() = "\"etag-patch\"".into();
                            let resp = serde_json::json!({
                                "id": "gist-ui-1",
                                "files": { scrivi::sync::SYNC_GIST_FILENAME: { "content": content } }
                            });
                            (200, Some("\"etag-patch\"".into()), resp.to_string())
                        }
                        _ => (404, None, "{}".into()),
                    };
                    let reason = match status {
                        200 => "OK",
                        201 => "Created",
                        304 => "Not Modified",
                        _ => "Not Found",
                    };
                    let mut head = format!("HTTP/1.1 {status} {reason}\r\nConnection: close\r\n");
                    if let Some(etag) = etag_hdr {
                        head.push_str(&format!("ETag: {etag}\r\n"));
                    }
                    if status != 304 {
                        head.push_str(&format!("Content-Length: {}\r\n", resp_body.len()));
                    }
                    head.push_str("\r\n");
                    let _ = stream.write_all(head.as_bytes());
                    if status != 304 {
                        let _ = stream.write_all(resp_body.as_bytes());
                    }
                    let _ = stream.flush();
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(5));
                }
                Err(_) => break,
            }
        }
    });

    let mut db = MemoryDb::open_in_memory().unwrap();
    let life_id = db.add_category("Life").unwrap();
    db.add_in_category("Desktop task", life_id).unwrap();

    let mut app = ScriviApp::new(
        db,
        Box::new(MockPlatform {
            state: Rc::new(RefCell::new(MockPlatformState::default())),
        }),
        None,
    )
    .with_sync_api_base(format!("http://{addr}"));
    let mut h = TestHarness::new(760.0, 640.0);
    pump_unpinned(&mut h, &mut app);

    // Open Settings -> enter token -> Enable Sync
    let settings_rect = app.snapshot().settings_rect.unwrap();
    h.click(&mut app, settings_rect.center());
    assert_eq!(app.active_modal_title(), Some("Settings"));
    let token_rect = app.snapshot().modal_sync_token_rect.unwrap();
    h.replace_text(&mut app, token_rect, "ghp_mock_token_123");
    let enable_btn = find_modal_button(&app, "Enable Sync");
    h.click(&mut app, enable_btn.center());

    let deadline = Instant::now() + Duration::from_secs(5);
    while app.db().unwrap().sync_config().is_none() {
        assert!(Instant::now() < deadline, "timed out waiting for sync configure");
        thread::sleep(Duration::from_millis(10));
        h.pump(&mut app);
    }
    assert_eq!(
        app.db().unwrap().sync_config().unwrap().gist_id,
        "gist-ui-1"
    );

    // Open Pair Phone (QR) modal and verify QR rect renders
    let pair_btn = find_modal_button(&app, "Pair Phone (QR)");
    h.click(&mut app, pair_btn.center());
    assert_eq!(app.active_modal_title(), Some("Pair Phone"));
    let qr_rect = app.snapshot().modal_qr_rect.expect("QR rect missing");
    assert!(qr_rect.width() >= 120.0 && qr_rect.height() >= 120.0);
    let close_qr = find_modal_button(&app, "Close");
    h.click(&mut app, close_qr.center());

    // Simulate mobile adding a todo to the remote Gist, then click Sync now
    let mut remote_snap: scrivi::sync::SyncSnapshot =
        serde_json::from_str(&stored_content.lock().unwrap()).unwrap();
    let life_sync_id = app.db().unwrap().category_sync_id(life_id).unwrap().to_string();
    remote_snap.todos.push(scrivi::sync::SyncTodo {
        sync_id: "mobile-todo-1".into(),
        title: "From Android".into(),
        done: false,
        category_sync_id: life_sync_id,
        parent_sync_id: None,
        position: 1,
        high_priority: true,
        completed_at: None,
        updated_at: i64::MAX / 4,
    });
    *stored_content.lock().unwrap() = serde_json::to_string(&remote_snap).unwrap();
    *stored_etag.lock().unwrap() = "\"etag-mobile\"".into();

    let sync_now_btn = find_modal_button(&app, "Sync now");
    h.click(&mut app, sync_now_btn.center());

    let deadline = Instant::now() + Duration::from_secs(5);
    while !app
        .db()
        .unwrap()
        .list_category_todos(life_id)
        .iter()
        .any(|t| t.title == "From Android")
    {
        assert!(Instant::now() < deadline, "timed out waiting for remote todo merge");
        thread::sleep(Duration::from_millis(10));
        h.pump(&mut app);
    }

    // Disconnect sync and verify local todos remain intact
    let disconnect_btn = find_modal_button(&app, "Disconnect");
    h.click(&mut app, disconnect_btn.center());
    assert_eq!(app.active_modal_title(), Some("Disconnect sync?"));
    let yes_btn = find_modal_button(&app, "Yes");
    h.click(&mut app, yes_btn.center());
    assert!(app.db().unwrap().sync_config().is_none());
    assert_eq!(app.db().unwrap().list_category_todos(life_id).len(), 2);

    stop.store(true, Ordering::Relaxed);
    let _ = server_handle.join();
}
