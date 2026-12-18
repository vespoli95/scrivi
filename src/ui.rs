use std::collections::{BTreeMap, HashMap};
use std::time::{Duration, Instant};

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    pos2, vec2, Color32, CornerRadius, CursorIcon, FontId, Id, Key, KeyboardShortcut, Modifiers,
    Pos2, Rect, Response, RichText, ScrollArea, Sense, Stroke, TextEdit, Ui, Vec2,
};

use crate::icons;
use crate::layout::{
    compute_category_drop_index, compute_category_grid_with_sizes, compute_heading_layout,
    compute_nested_todo_drop, compute_pinned_category_stack, CategorySizeOverride, TodoDropRow,
    TodoDropTarget, CELL_MAX_HEIGHT, CELL_MAX_WIDTH, CELL_MIN_HEIGHT, CELL_MIN_WIDTH, GRID_GAP,
    SUBTODO_INDENT,
};
use crate::options::WindowPlatform;
use crate::store::{
    civil_from_days, format_date_long, format_date_short, CompletedItem, MemoryDb, Todo,
    CATEGORY_EMOJIS,
};
use crate::sync::{
    format_pairing_uri, merge_snapshots, now_utc_ms, SyncCommand, SyncController, SyncEvent,
    SyncStatus, DEFAULT_GITHUB_API_BASE,
};
use crate::theme::{
    apply_egui_theme, category_color, palette, priority_highlight_colors, APP_THEMES,
    CATEGORY_COLORS, DEFAULT_THEME, FONT_SIZE_BODY, FONT_SIZE_BUTTON, FONT_SIZE_HEADING,
    FONT_SIZE_SMALL, FONT_SIZE_TITLE,
};
use crate::updates::{UpdateController, UpdateEvent};

pub const SINGLELINE_TEXTBOX_MARGIN: egui::Margin = egui::Margin::symmetric(10, 6);
pub const MULTILINE_TEXTBOX_MARGIN: egui::Margin = egui::Margin::symmetric(8, 5);

#[derive(Clone, Debug)]
pub struct RenderedTitleLine {
    pub text: String,
    pub text_rect: Rect,
    pub strike_segment: Option<(Pos2, Pos2)>,
}

#[derive(Clone, Debug)]
pub struct TodoTitleMetrics {
    pub rect: Rect,
    pub required_height: f32,
    pub lines: Vec<RenderedTitleLine>,
}

#[derive(Clone, Debug)]
pub struct TodoRowRects {
    pub row_rect: Rect,
    pub handle_rect: Rect,
    pub checkbox_rect: Rect,
    pub title_rect: Rect,
    pub priority_rect: Rect,
    pub edit_rect: Rect,
    pub delete_rect: Rect,
    /// Horizontal indent of the row content (non-zero for nested sub-items).
    pub indent: f32,
    pub has_children: bool,
    pub parent_id: Option<i64>,
    pub high_priority: bool,
    pub highlight_fill: Option<Color32>,
}

#[derive(Clone, Debug)]
pub struct CategoryPanelRects {
    pub card_rect: Rect,
    pub handle_rect: Rect,
    pub emoji_rect: Rect,
    pub label_rect: Rect,
    pub heading_avail_rect: Rect,
    pub color_rect: Rect,
    pub delete_rect: Rect,
    pub todo_input_rect: Rect,
    pub todo_add_rect: Rect,
    pub scroll_rect: Rect,
    pub content_height: f32,
    pub resize_handle_rect: Option<Rect>,
    pub width_resize_handle_rect: Option<Rect>,
    pub corner_resize_handle_rect: Option<Rect>,
    pub todo_rows: Vec<(i64, TodoRowRects)>,
}

#[derive(Clone, Debug)]
pub struct UiSnapshot {
    pub pin_rect: Option<Rect>,
    pub settings_rect: Option<Rect>,
    pub delete_completed_rect: Option<Rect>,
    pub delete_completed_enabled: bool,
    pub completed_page_rect: Option<Rect>,
    pub completed_back_rect: Option<Rect>,
    pub completed_date_headers: Vec<String>,
    pub completed_item_titles: Vec<String>,
    pub completed_item_delete_rects: Vec<(i64, Rect)>,
    pub new_cat_emoji_rect: Option<Rect>,
    pub new_cat_input_rect: Option<Rect>,
    pub new_cat_add_rect: Option<Rect>,
    pub empty_categories_rect: Option<Rect>,
    pub outer_scroll_rect: Rect,
    pub outer_content_height: f32,
    pub category_panels: HashMap<i64, CategoryPanelRects>,
    pub title_metrics: HashMap<i64, TodoTitleMetrics>,
    pub modal_rect: Option<Rect>,
    pub modal_title: Option<String>,
    pub modal_message: Option<String>,
    pub modal_buttons: Vec<(String, Rect)>,
    pub modal_input_rect: Option<Rect>,
    pub modal_emoji_rects: Vec<(String, Rect)>,
    pub modal_theme_combo_rect: Option<Rect>,
    pub modal_theme_items: Vec<(String, Rect)>,
    pub modal_startup_check_rect: Option<Rect>,
    pub modal_startup_disabled: bool,
    pub modal_startup_checked: bool,
    pub modal_sync_token_rect: Option<Rect>,
    pub modal_sync_gist_rect: Option<Rect>,
    pub modal_sync_status: Option<String>,
    pub modal_qr_rect: Option<Rect>,
}

impl Default for UiSnapshot {
    fn default() -> Self {
        Self {
            pin_rect: None,
            settings_rect: None,
            delete_completed_rect: None,
            delete_completed_enabled: false,
            completed_page_rect: None,
            completed_back_rect: None,
            completed_date_headers: Vec::new(),
            completed_item_titles: Vec::new(),
            completed_item_delete_rects: Vec::new(),
            new_cat_emoji_rect: None,
            new_cat_input_rect: None,
            new_cat_add_rect: None,
            empty_categories_rect: None,
            outer_scroll_rect: Rect::NOTHING,
            outer_content_height: 0.0,
            category_panels: HashMap::new(),
            title_metrics: HashMap::new(),
            modal_rect: None,
            modal_title: None,
            modal_message: None,
            modal_buttons: Vec::new(),
            modal_input_rect: None,
            modal_emoji_rects: Vec::new(),
            modal_theme_combo_rect: None,
            modal_theme_items: Vec::new(),
            modal_startup_check_rect: None,
            modal_startup_disabled: false,
            modal_startup_checked: false,
            modal_sync_token_rect: None,
            modal_sync_gist_rect: None,
            modal_sync_status: None,
            modal_qr_rect: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ActivePage {
    Board,
    Completed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DragPayload {
    Category(i64),
    Todo(i64),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ResizeAxis {
    Vertical,
    Horizontal,
    Both,
}

#[derive(Clone, Copy, Debug)]
struct ActiveCategoryResize {
    category_id: i64,
    axis: ResizeAxis,
    start_pointer: Pos2,
    start_outer_scroll: f32,
    start_width: f32,
    start_height: f32,
    current_width: f32,
    current_height: f32,
    moved: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum EmojiTarget {
    NewCategory,
    Category(i64),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum ConfirmKind {
    DeleteCategory(i64),
    DeleteTodoWithChildren(i64),
    DisconnectSync,
    InstallUpdate {
        version: String,
        download_url: String,
    },
}

#[derive(Clone, Debug)]
enum Modal {
    Error {
        message: String,
        close_app_on_ok: bool,
    },
    Confirm {
        title: String,
        message: String,
        kind: ConfirmKind,
    },
    EmojiPicker {
        selected: String,
        target: EmojiTarget,
    },
    ColorPicker {
        category_id: i64,
        selected: String,
    },
    EditTodo {
        todo_id: i64,
        draft: String,
        request_focus: bool,
    },
    Settings {
        startup_checked: bool,
        startup_disabled: bool,
        theme_popup_open: bool,
        sync_token_draft: String,
        sync_gist_draft: String,
    },
    PairPhone {
        pairing_uri: String,
        gist_id: String,
        copied: bool,
    },
    DownloadingUpdate,
}

#[derive(Clone, Copy, Debug)]
enum ButtonImportance {
    Low,
    Medium,
    High,
}

pub struct ScriviApp {
    db: Option<MemoryDb>,
    platform: Box<dyn WindowPlatform>,
    pinned: bool,
    pending_startup_pin: bool,
    active_page: ActivePage,
    new_category_name: String,
    new_category_icon: String,
    focus_new_category: bool,
    todo_drafts: HashMap<i64, String>,
    focus_todo_entry: Option<i64>,
    outer_scroll_offset: f32,
    outer_content_height: f32,
    outer_scroll_rect: Rect,
    inner_scroll_offsets: HashMap<i64, f32>,
    inner_content_heights: HashMap<i64, f32>,
    inner_scroll_rects: HashMap<i64, Rect>,
    grid_columns: usize,
    grid_width: f32,
    category_rects: HashMap<i64, Rect>,
    todo_row_rects: HashMap<i64, Vec<TodoDropRow>>,
    active_drag: Option<DragPayload>,
    hovered_category: Option<i64>,
    last_drag_pos: Option<Pos2>,
    active_resize: Option<ActiveCategoryResize>,
    last_resize_pos: Option<Pos2>,
    last_auto_scroll: Option<Instant>,
    modals: Vec<(u64, Modal)>,
    next_modal_id: u64,
    updates: Option<UpdateController>,
    sync: Option<SyncController>,
    sync_api_base: String,
    sync_status: SyncStatus,
    last_synced_revision: u64,
    pending_sync_push_at: Option<Instant>,
    theme_applied: String,
    should_close: bool,
    last_cursor_icon: CursorIcon,
    snapshot: UiSnapshot,
}

impl ScriviApp {
    pub fn new(
        db: MemoryDb,
        platform: Box<dyn WindowPlatform>,
        updates: Option<UpdateController>,
    ) -> Self {
        let pending_startup_pin = platform.supports_pin();
        let sync_status = if db.sync_config().is_some() {
            SyncStatus::Idle {
                last_synced_ms: None,
            }
        } else {
            SyncStatus::Disabled
        };
        let last_synced_revision = db.local_revision();
        Self {
            db: Some(db),
            platform,
            pinned: false,
            pending_startup_pin,
            active_page: ActivePage::Board,
            new_category_name: String::new(),
            new_category_icon: String::new(),
            focus_new_category: false,
            todo_drafts: HashMap::new(),
            focus_todo_entry: None,
            outer_scroll_offset: 0.0,
            outer_content_height: 0.0,
            outer_scroll_rect: Rect::NOTHING,
            inner_scroll_offsets: HashMap::new(),
            inner_content_heights: HashMap::new(),
            inner_scroll_rects: HashMap::new(),
            grid_columns: 2,
            grid_width: 0.0,
            category_rects: HashMap::new(),
            todo_row_rects: HashMap::new(),
            active_drag: None,
            hovered_category: None,
            last_drag_pos: None,
            active_resize: None,
            last_resize_pos: None,
            last_auto_scroll: None,
            modals: Vec::new(),
            next_modal_id: 1,
            updates,
            sync: None,
            sync_api_base: DEFAULT_GITHUB_API_BASE.to_string(),
            sync_status,
            last_synced_revision,
            pending_sync_push_at: None,
            theme_applied: String::new(),
            should_close: false,
            last_cursor_icon: CursorIcon::Default,
            snapshot: UiSnapshot::default(),
        }
    }

    pub fn with_sync(mut self, sync: Option<SyncController>) -> Self {
        self.sync = sync;
        self
    }

    pub fn with_sync_api_base(mut self, api_base: impl Into<String>) -> Self {
        self.sync_api_base = api_base.into();
        self
    }

    pub fn sync_status(&self) -> &SyncStatus {
        &self.sync_status
    }

    pub fn startup_error(message: impl Into<String>) -> Self {
        #[cfg(not(windows))]
        let platform: Box<dyn WindowPlatform> = Box::new(crate::options::DefaultPlatform);
        #[cfg(windows)]
        let platform: Box<dyn WindowPlatform> = Box::new(crate::options::WindowsPlatform::new(0));

        Self {
            db: None,
            platform,
            pinned: false,
            pending_startup_pin: false,
            active_page: ActivePage::Board,
            new_category_name: String::new(),
            new_category_icon: String::new(),
            focus_new_category: false,
            todo_drafts: HashMap::new(),
            focus_todo_entry: None,
            outer_scroll_offset: 0.0,
            outer_content_height: 0.0,
            outer_scroll_rect: Rect::NOTHING,
            inner_scroll_offsets: HashMap::new(),
            inner_content_heights: HashMap::new(),
            inner_scroll_rects: HashMap::new(),
            grid_columns: 2,
            grid_width: 0.0,
            category_rects: HashMap::new(),
            todo_row_rects: HashMap::new(),
            active_drag: None,
            hovered_category: None,
            last_drag_pos: None,
            active_resize: None,
            last_resize_pos: None,
            last_auto_scroll: None,
            modals: vec![(
                1,
                Modal::Error {
                    message: message.into(),
                    close_app_on_ok: true,
                },
            )],
            next_modal_id: 2,
            updates: None,
            sync: None,
            sync_api_base: DEFAULT_GITHUB_API_BASE.to_string(),
            sync_status: SyncStatus::Disabled,
            last_synced_revision: 0,
            pending_sync_push_at: None,
            theme_applied: String::new(),
            should_close: false,
            last_cursor_icon: CursorIcon::Default,
            snapshot: UiSnapshot::default(),
        }
    }

    pub fn db(&self) -> Option<&MemoryDb> {
        self.db.as_ref()
    }

    pub fn db_mut(&mut self) -> Option<&mut MemoryDb> {
        self.db.as_mut()
    }

    pub fn is_pinned(&self) -> bool {
        self.pinned
    }

    pub fn outer_scroll_offset(&self) -> f32 {
        self.outer_scroll_offset
    }

    pub fn inner_scroll_offset(&self, category_id: i64) -> f32 {
        self.inner_scroll_offsets
            .get(&category_id)
            .copied()
            .unwrap_or(0.0)
    }

    pub fn set_inner_scroll_offset_for_test(&mut self, category_id: i64, offset: f32) {
        let max_off = (self
            .inner_content_heights
            .get(&category_id)
            .copied()
            .unwrap_or(0.0)
            - self
                .inner_scroll_rects
                .get(&category_id)
                .map(|r| r.height())
                .unwrap_or(0.0))
        .max(0.0);
        self.inner_scroll_offsets
            .insert(category_id, offset.clamp(0.0, max_off));
    }

    pub fn set_outer_scroll_offset_for_test(&mut self, offset: f32) {
        let max_off = (self.outer_content_height - self.outer_scroll_rect.height()).max(0.0);
        self.outer_scroll_offset = offset.clamp(0.0, max_off);
    }

    pub fn snapshot(&self) -> &UiSnapshot {
        &self.snapshot
    }

    pub fn last_cursor_icon(&self) -> CursorIcon {
        self.last_cursor_icon
    }

    pub fn is_closing(&self) -> bool {
        self.should_close
    }

    pub fn new_category_name(&self) -> &str {
        &self.new_category_name
    }

    pub fn todo_draft(&self, category_id: i64) -> &str {
        self.todo_drafts
            .get(&category_id)
            .map(String::as_str)
            .unwrap_or("")
    }

    pub fn active_modal_title(&self) -> Option<&str> {
        self.snapshot.modal_title.as_deref()
    }

    pub fn scroll_near(&mut self, point: Pos2) {
        if self.outer_scroll_rect.contains(point) {
            let max_outer = (self.outer_content_height - self.outer_scroll_rect.height()).max(0.0);
            let before = self.outer_scroll_offset;
            if point.y < self.outer_scroll_rect.top() + 24.0 {
                self.outer_scroll_offset = (self.outer_scroll_offset - 12.0).clamp(0.0, max_outer);
            } else if point.y > self.outer_scroll_rect.bottom() - 24.0 {
                self.outer_scroll_offset = (self.outer_scroll_offset + 12.0).clamp(0.0, max_outer);
            }
            if (self.outer_scroll_offset - before).abs() > f32::EPSILON {
                return;
            }
        }
        if let Some(cat_id) = self.category_at_point(point) {
            if let Some(&inner_rect) = self.inner_scroll_rects.get(&cat_id) {
                if inner_rect.contains(point) {
                    let max_inner = (self
                        .inner_content_heights
                        .get(&cat_id)
                        .copied()
                        .unwrap_or(0.0)
                        - inner_rect.height())
                    .max(0.0);
                    let offset = self.inner_scroll_offsets.entry(cat_id).or_insert(0.0);
                    if point.y < inner_rect.top() + 24.0 {
                        *offset = (*offset - 12.0).clamp(0.0, max_inner);
                    } else if point.y > inner_rect.bottom() - 24.0 {
                        *offset = (*offset + 12.0).clamp(0.0, max_inner);
                    }
                }
            }
        }
    }

    fn current_theme_name(&self) -> &str {
        self.db
            .as_ref()
            .map(MemoryDb::app_theme)
            .unwrap_or(DEFAULT_THEME)
    }

    fn push_modal(&mut self, modal: Modal) {
        let id = self.next_modal_id;
        self.next_modal_id += 1;
        self.modals.push((id, modal));
    }

    fn push_error(&mut self, message: impl Into<String>) {
        self.push_modal(Modal::Error {
            message: message.into(),
            close_app_on_ok: false,
        });
    }

    fn poll_updates(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        if let Some(ctrl) = &self.updates {
            while let Some(ev) = ctrl.try_recv() {
                events.push(ev);
            }
        }
        for ev in events {
            match ev {
                UpdateEvent::Available(info) => {
                    let suppressed = self
                        .updates
                        .as_ref()
                        .and_then(|c| c.declined_version.as_ref())
                        == Some(&info.version);
                    let already_prompted = self.modals.iter().any(|(_, m)| {
                        matches!(
                            m,
                            Modal::Confirm {
                                kind: ConfirmKind::InstallUpdate { .. },
                                ..
                            } | Modal::DownloadingUpdate
                        )
                    });
                    if !suppressed && !already_prompted {
                        self.push_modal(Modal::Confirm {
                            title: "Update available".into(),
                            message: format!(
                                "scrivi {} is available (installed: {}).\nDownload and run the unsigned installer now?\nScrivi will restart. Your todos will be kept.",
                                info.version,
                                crate::updates::APP_VERSION
                            ),
                            kind: ConfirmKind::InstallUpdate {
                                version: info.version,
                                download_url: info.download_url,
                            },
                        });
                    }
                }
                UpdateEvent::InstallFinished(res) => {
                    self.modals
                        .retain(|(_, m)| !matches!(m, Modal::DownloadingUpdate));
                    match res {
                        Ok(()) => {
                            self.should_close = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        Err(err) => {
                            self.push_error(err);
                        }
                    }
                }
            }
        }
    }

    fn poll_sync(&mut self, ctx: &egui::Context) {
        let mut events = Vec::new();
        if let Some(ctrl) = &self.sync {
            while let Some(ev) = ctrl.try_recv() {
                events.push(ev);
            }
        }

        for ev in events {
            match ev {
                SyncEvent::Status(status) => {
                    self.sync_status = status;
                }
                SyncEvent::Configured {
                    config,
                    merged,
                    etag,
                } => {
                    let mut errs = Vec::new();
                    let mut saved = false;
                    if let Some(db) = self.db.as_mut() {
                        match db.set_sync_config(Some(&config), etag.as_deref()) {
                            Ok(()) => {
                                saved = true;
                                let latest = merge_snapshots(&db.export_sync_snapshot(), &merged);
                                if let Err(err) = db.apply_sync_snapshot(&latest) {
                                    errs.push(err.to_string());
                                }
                                self.last_synced_revision = db.local_revision();
                                self.pending_sync_push_at = (latest != merged)
                                    .then(|| Instant::now() + Duration::from_secs(2));
                            }
                            Err(err) => errs.push(err.to_string()),
                        }
                    }
                    for err in errs {
                        self.push_error(err);
                    }
                    if saved {
                        for (_, modal) in self.modals.iter_mut() {
                            if let Modal::Settings {
                                sync_token_draft,
                                sync_gist_draft,
                                ..
                            } = modal
                            {
                                sync_token_draft.clear();
                                sync_gist_draft.clear();
                            }
                        }
                    }
                }
                SyncEvent::Merged { snapshot, etag } => {
                    let mut errs = Vec::new();
                    if let Some(db) = self.db.as_mut() {
                        let latest = merge_snapshots(&db.export_sync_snapshot(), &snapshot);
                        if let Err(err) = db.apply_sync_snapshot(&latest) {
                            errs.push(err.to_string());
                        }
                        if let Err(err) = db.set_sync_etag(etag.as_deref()) {
                            errs.push(err.to_string());
                        }
                        self.last_synced_revision = db.local_revision();
                        self.pending_sync_push_at =
                            (latest != snapshot).then(|| Instant::now() + Duration::from_secs(2));
                    }
                    for err in errs {
                        self.push_error(err);
                    }
                }
                SyncEvent::ConfigureFailed(err) => {
                    self.sync_status = SyncStatus::Error(err.clone());
                    self.push_error(err);
                }
                SyncEvent::RequestSnapshot => {
                    if let (Some(ctrl), Some(db)) = (&self.sync, &self.db) {
                        if db.sync_config().is_some() {
                            ctrl.send(SyncCommand::SyncNow {
                                snapshot: db.export_sync_snapshot(),
                                force_push: false,
                            });
                        }
                    }
                }
            }
        }

        if let (Some(ctrl), Some(db)) = (&self.sync, &self.db) {
            if db.sync_config().is_some() {
                let rev = db.local_revision();
                if rev != self.last_synced_revision {
                    self.last_synced_revision = rev;
                    self.pending_sync_push_at = Some(Instant::now() + Duration::from_secs(2));
                }
                if let Some(deadline) = self.pending_sync_push_at {
                    let now = Instant::now();
                    if now >= deadline {
                        self.pending_sync_push_at = None;
                        ctrl.send(SyncCommand::SyncNow {
                            snapshot: db.export_sync_snapshot(),
                            force_push: true,
                        });
                    } else {
                        ctx.request_repaint_after(deadline.saturating_duration_since(now));
                    }
                }
            }
        }
    }

    fn category_at_point(&self, point: Pos2) -> Option<i64> {
        if !self.outer_scroll_rect.contains(point) {
            return None;
        }
        let db = self.db.as_ref()?;
        for group in db.list_categories() {
            if let Some(&rect) = self.category_rects.get(&group.id) {
                if rect.contains(point) {
                    return Some(group.id);
                }
            }
        }
        None
    }

    fn handle_drag_state(&mut self, ctx: &egui::Context) {
        let Some(drag) = self.active_drag else {
            return;
        };

        let pointer_down = ctx.input(|i| i.pointer.primary_down());
        let pointer_pos = ctx
            .input(|i| i.pointer.interact_pos())
            .or(self.last_drag_pos);

        if pointer_down {
            if let Some(pos) = pointer_pos {
                self.last_drag_pos = Some(pos);
                self.hovered_category = self.category_at_point(pos);
                let now = Instant::now();
                let should_tick = self
                    .last_auto_scroll
                    .is_none_or(|prev| now.duration_since(prev) >= Duration::from_millis(60));
                if should_tick {
                    self.scroll_near(pos);
                    self.last_auto_scroll = Some(now);
                }
                ctx.request_repaint_after(Duration::from_millis(60));
            }
            return;
        }

        // Pointer released: finalize drop
        self.active_drag = None;
        self.hovered_category = None;
        self.last_auto_scroll = None;
        let drop_point = pointer_pos.or(self.last_drag_pos);
        self.last_drag_pos = None;

        let Some(point) = drop_point else {
            return;
        };

        match drag {
            DragPayload::Category(id) => self.drop_category(id, point),
            DragPayload::Todo(id) => self.drop_todo(id, point),
        }
    }

    fn handle_resize_state(&mut self, ctx: &egui::Context) {
        let Some(mut resize) = self.active_resize else {
            return;
        };

        if self.pinned || !self.modals.is_empty() {
            self.active_resize = None;
            self.last_resize_pos = None;
            return;
        }

        let pointer_down = ctx.input(|i| i.pointer.primary_down());
        let pointer_pos = ctx
            .input(|i| i.pointer.interact_pos())
            .or(self.last_resize_pos);
        let max_drag_width = self.grid_width.clamp(CELL_MIN_WIDTH, CELL_MAX_WIDTH);

        let update_resize = |resize: &mut ActiveCategoryResize, pos: Pos2, outer_scroll: f32| {
            let delta_x = pos.x - resize.start_pointer.x;
            let delta_y =
                (pos.y + outer_scroll) - (resize.start_pointer.y + resize.start_outer_scroll);
            match resize.axis {
                ResizeAxis::Vertical => {
                    if delta_y.abs() >= 1.0 {
                        resize.moved = true;
                    }
                    resize.current_height =
                        (resize.start_height + delta_y).clamp(CELL_MIN_HEIGHT, CELL_MAX_HEIGHT);
                }
                ResizeAxis::Horizontal => {
                    if delta_x.abs() >= 1.0 {
                        resize.moved = true;
                    }
                    resize.current_width =
                        (resize.start_width + delta_x).clamp(CELL_MIN_WIDTH, max_drag_width);
                }
                ResizeAxis::Both => {
                    if delta_x.abs() >= 1.0 || delta_y.abs() >= 1.0 {
                        resize.moved = true;
                    }
                    resize.current_width =
                        (resize.start_width + delta_x).clamp(CELL_MIN_WIDTH, max_drag_width);
                    resize.current_height =
                        (resize.start_height + delta_y).clamp(CELL_MIN_HEIGHT, CELL_MAX_HEIGHT);
                }
            }
        };

        if pointer_down {
            let cursor = match resize.axis {
                ResizeAxis::Vertical => CursorIcon::ResizeVertical,
                ResizeAxis::Horizontal => CursorIcon::ResizeHorizontal,
                ResizeAxis::Both => CursorIcon::ResizeNwSe,
            };
            ctx.set_cursor_icon(cursor);
            if let Some(pos) = pointer_pos {
                self.last_resize_pos = Some(pos);
                if matches!(resize.axis, ResizeAxis::Vertical | ResizeAxis::Both)
                    && self.outer_scroll_rect.is_positive()
                {
                    let max_outer =
                        (self.outer_content_height - self.outer_scroll_rect.height()).max(0.0);
                    let now = Instant::now();
                    let should_tick = self
                        .last_auto_scroll
                        .is_none_or(|prev| now.duration_since(prev) >= Duration::from_millis(60));
                    if should_tick {
                        if pos.y < self.outer_scroll_rect.top() + 24.0 {
                            self.outer_scroll_offset =
                                (self.outer_scroll_offset - 12.0).clamp(0.0, max_outer);
                            self.last_auto_scroll = Some(now);
                        } else if pos.y > self.outer_scroll_rect.bottom() - 24.0 {
                            self.outer_scroll_offset =
                                (self.outer_scroll_offset + 12.0).clamp(0.0, max_outer);
                            self.last_auto_scroll = Some(now);
                        }
                    }
                    if pos.y < self.outer_scroll_rect.top() + 24.0
                        || pos.y > self.outer_scroll_rect.bottom() - 24.0
                    {
                        ctx.request_repaint_after(Duration::from_millis(60));
                    }
                }
                update_resize(&mut resize, pos, self.outer_scroll_offset);
            }
            self.active_resize = Some(resize);
            return;
        }

        // Pointer released: finalize dimensions
        self.active_resize = None;
        self.last_auto_scroll = None;
        let release_pos = pointer_pos.or(self.last_resize_pos);
        self.last_resize_pos = None;

        if let Some(pos) = release_pos {
            update_resize(&mut resize, pos, self.outer_scroll_offset);
        }

        if resize.moved {
            let saved_w = resize
                .current_width
                .round()
                .clamp(CELL_MIN_WIDTH, max_drag_width) as i64;
            let saved_h = resize
                .current_height
                .round()
                .clamp(CELL_MIN_HEIGHT, CELL_MAX_HEIGHT) as i64;
            let can_persist_width = self.grid_width > CELL_MIN_WIDTH + 0.5;
            if let Some(db) = self.db.as_mut() {
                let res = match resize.axis {
                    ResizeAxis::Vertical => db.set_category_height(resize.category_id, Some(saved_h)),
                    ResizeAxis::Horizontal => {
                        if can_persist_width {
                            db.set_category_width(resize.category_id, Some(saved_w))
                        } else {
                            Ok(())
                        }
                    }
                    ResizeAxis::Both => {
                        if can_persist_width {
                            db.set_category_size(resize.category_id, Some(saved_w), Some(saved_h))
                        } else {
                            db.set_category_height(resize.category_id, Some(saved_h))
                        }
                    }
                };
                if let Err(err) = res {
                    self.push_error(err.to_string());
                }
            }
        }
    }

    fn drop_category(&mut self, id: i64, point: Pos2) {
        let Some(target_id) = self.category_at_point(point) else {
            return;
        };
        if target_id == id {
            return;
        }
        let Some(&target_rect) = self.category_rects.get(&target_id) else {
            return;
        };
        let Some(db) = self.db.as_mut() else {
            return;
        };
        let ordered_ids: Vec<i64> = db.list_categories().into_iter().map(|c| c.id).collect();
        let index = compute_category_drop_index(
            &ordered_ids,
            id,
            target_id,
            target_rect,
            point,
            self.grid_columns,
        );
        if let Err(err) = db.move_category(id, index as isize) {
            self.push_error(err.to_string());
        }
    }

    fn drop_todo(&mut self, id: i64, point: Pos2) {
        let Some(target_cat_id) = self.category_at_point(point) else {
            return;
        };
        let row_rects = self
            .todo_row_rects
            .get(&target_cat_id)
            .cloned()
            .unwrap_or_default();
        let nest_x = self
            .inner_scroll_rects
            .get(&target_cat_id)
            .map(|r| r.left())
            .unwrap_or(0.0)
            + SUBTODO_INDENT;
        let Some(db) = self.db.as_mut() else {
            return;
        };
        let dragging_has_children = db.has_children(id);
        let target =
            compute_nested_todo_drop(&row_rects, id, dragging_has_children, point, nest_x);
        if let Err(err) = db.move_todo_to(id, target_cat_id, target.parent_id, target.index as isize)
        {
            self.push_error(err.to_string());
        }
    }

    fn try_add_category(&mut self) {
        let Some(db) = self.db.as_mut() else {
            return;
        };
        match db.add_category_with_icon(&self.new_category_name, &self.new_category_icon) {
            Ok(_) => {
                self.new_category_name.clear();
                self.new_category_icon.clear();
                self.focus_new_category = true;
            }
            Err(err) => {
                self.push_error(err.to_string());
            }
        }
    }

    fn open_settings_modal(&mut self) {
        let (startup_checked, startup_disabled, read_err) = if self.platform.supports_startup() {
            match self.platform.startup_enabled() {
                Ok(enabled) => (enabled, false, None),
                Err(err) => (false, true, Some(err)),
            }
        } else {
            (false, false, None)
        };
        self.push_modal(Modal::Settings {
            startup_checked,
            startup_disabled,
            theme_popup_open: false,
            sync_token_draft: String::new(),
            sync_gist_draft: String::new(),
        });
        if let Some(err) = read_err {
            self.push_error(err);
        }
    }

    pub fn render(&mut self, ctx: &egui::Context) {
        if self.pending_startup_pin {
            self.pending_startup_pin = false;
            if self.platform.supports_pin() && !self.pinned {
                match self.platform.set_pinned_on_startup(ctx) {
                    Ok(()) => {
                        self.pinned = true;
                        self.outer_scroll_offset = 0.0;
                    }
                    Err(err) => self.push_error(err),
                }
            }
        } else {
            self.platform.enforce_min_window_size(ctx);
        }

        self.poll_updates(ctx);
        self.poll_sync(ctx);

        let theme_name = self.current_theme_name().to_string();
        if self.theme_applied != theme_name {
            apply_egui_theme(ctx, &theme_name);
            self.theme_applied = theme_name.clone();
        }

        // Handle drag update/drop before resetting per-frame geometry or at end?
        // Using previous frame's rects lets drop hit-testing work accurately even on release frame!
        self.handle_drag_state(ctx);
        self.handle_resize_state(ctx);

        self.snapshot = UiSnapshot::default();
        self.category_rects.clear();
        self.todo_row_rects.clear();
        self.inner_scroll_rects.clear();

        let p = palette(&theme_name);
        let has_modal = !self.modals.is_empty();
        let panel_margin = if self.pinned { 8 } else { 12 };
        let header_gap = if self.pinned { 6.0 } else { 10.0 };

        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(p.background)
                    .inner_margin(panel_margin),
            )
            .show(ctx, |ui| {
                let panel_inner_rect = ui.max_rect();
                ui.add_enabled_ui(!has_modal, |ui| {
                    if self.pinned {
                        self.active_page = ActivePage::Board;
                    }
                    match self.active_page {
                        ActivePage::Board => {
                            self.render_header(ui, &theme_name);
                            ui.add_space(header_gap);
                            self.render_category_grid(ui, panel_inner_rect, &theme_name);
                        }
                        ActivePage::Completed => {
                            self.render_completed_header(ui, &theme_name);
                            ui.add_space(header_gap);
                            self.render_completed_page(ui, panel_inner_rect, &theme_name);
                        }
                    }
                });
            });

        self.render_modals(ctx, &theme_name);

        if self.should_close {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }

        self.last_cursor_icon = ctx.output(|o| o.cursor_icon);
    }

    fn render_pin_button(&mut self, ui: &mut Ui, theme_name: &str) {
        if !self.platform.supports_pin() {
            return;
        }
        let pin_label = if self.pinned { "Unpin" } else { "Pin" };
        let importance = if self.pinned {
            ButtonImportance::High
        } else {
            ButtonImportance::Medium
        };
        let pin_resp = icon_text_button(
            ui,
            pin_label,
            importance,
            theme_name,
            icons::paint_pin,
        );
        self.snapshot.pin_rect = Some(pin_resp.rect);
        if pin_resp.clicked() {
            let next = !self.pinned;
            match self.platform.set_pinned(ui.ctx(), next) {
                Ok(()) => {
                    self.pinned = next;
                    if next {
                        self.outer_scroll_offset = 0.0;
                    }
                }
                Err(err) => self.push_error(err),
            }
        }
    }

    fn render_header(&mut self, ui: &mut Ui, theme_name: &str) {
        let p = palette(theme_name);
        if self.pinned {
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("scrivi")
                        .size(FONT_SIZE_HEADING)
                        .strong()
                        .italics()
                        .color(p.foreground),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    self.render_pin_button(ui, theme_name);
                });
            });
            return;
        }

        let completed_count = self.db.as_ref().map_or(0, MemoryDb::completed_todo_count);
        let wide_header = ui.available_width() >= 540.0;

        ui.vertical(|ui| {
            // Top bar: title + actions + Pin/Settings
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("scrivi")
                        .size(FONT_SIZE_TITLE)
                        .strong()
                        .italics()
                        .color(p.foreground),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let settings_resp = icon_text_button(
                        ui,
                        "Settings",
                        ButtonImportance::Medium,
                        theme_name,
                        icons::paint_settings,
                    );
                    self.snapshot.settings_rect = Some(settings_resp.rect);
                    if settings_resp.clicked() {
                        self.open_settings_modal();
                    }

                    if self.platform.supports_pin() {
                        ui.add_space(6.0);
                        self.render_pin_button(ui, theme_name);
                    }

                    if wide_header {
                        ui.add_space(6.0);
                        self.render_completed_actions(ui, completed_count, theme_name);
                    }
                });
            });

            if !wide_header {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        self.render_completed_actions(ui, completed_count, theme_name);
                    });
                });
            }

            ui.add_space(6.0);

            // Add category row
            ui.horizontal(|ui| {
                let row_min_height = (ui
                    .fonts(|f| f.row_height(&FontId::proportional(FONT_SIZE_BODY)))
                    + SINGLELINE_TEXTBOX_MARGIN.sum().y)
                    .max(32.0);
                let emoji_resp = emoji_button(
                    ui,
                    &self.new_category_icon,
                    false,
                    vec2(row_min_height, row_min_height),
                    theme_name,
                );
                self.snapshot.new_cat_emoji_rect = Some(emoji_resp.rect);
                if emoji_resp.clicked() {
                    self.push_modal(Modal::EmojiPicker {
                        selected: self.new_category_icon.clone(),
                        target: EmojiTarget::NewCategory,
                    });
                }

                let add_width = icon_text_button_width(ui, "Add category").max(128.0);
                let spacing = ui.spacing().item_spacing.x;
                let entry_margin = SINGLELINE_TEXTBOX_MARGIN;
                let entry_outer_width = (ui.available_width() - add_width - spacing)
                    .max(entry_margin.sum().x + 24.0);
                let entry_inner_width = (entry_outer_width - entry_margin.sum().x).max(0.0);

                let input_id = Id::new("new_category_name_input");
                let output = TextEdit::singleline(&mut self.new_category_name)
                    .id(input_id)
                    .font(FontId::proportional(FONT_SIZE_BODY))
                    .hint_text("Category name (Life, Money, Work...)")
                    .desired_width(entry_inner_width)
                    .margin(entry_margin)
                    .show(ui);
                self.snapshot.new_cat_input_rect = Some(output.response.rect);

                if self.focus_new_category {
                    output.response.request_focus();
                    self.focus_new_category = false;
                }

                let submitted = output.response.lost_focus()
                    && ui.input(|i| i.key_pressed(Key::Enter));

                let add_height = (output.response.rect + entry_margin)
                    .height()
                    .max(row_min_height);
                let add_resp = icon_text_button_sized(
                    ui,
                    "Add category",
                    vec2(add_width, add_height),
                    ButtonImportance::High,
                    theme_name,
                    icons::paint_plus,
                );
                self.snapshot.new_cat_add_rect = Some(add_resp.rect);

                if submitted || add_resp.clicked() {
                    self.try_add_category();
                }
            });
        });
    }

    fn render_completed_actions(&mut self, ui: &mut Ui, completed_count: usize, theme_name: &str) {
        let completed_resp = icon_text_button(
            ui,
            "Completed",
            ButtonImportance::Medium,
            theme_name,
            icons::paint_check_circle,
        );
        self.snapshot.completed_page_rect = Some(completed_resp.rect);
        if completed_resp.clicked() {
            self.active_page = ActivePage::Completed;
        }

        ui.add_space(6.0);

        let delete_label = if completed_count > 0 {
            format!("Delete completed ({completed_count})")
        } else {
            "Delete completed".to_string()
        };
        let enabled = completed_count > 0;
        let delete_resp = ui
            .add_enabled_ui(enabled, |ui| {
                icon_text_button(
                    ui,
                    &delete_label,
                    ButtonImportance::Medium,
                    theme_name,
                    icons::paint_trash,
                )
            })
            .inner;
        self.snapshot.delete_completed_rect = Some(delete_resp.rect);
        self.snapshot.delete_completed_enabled = enabled;
        if enabled && delete_resp.clicked() {
            if let Some(db) = self.db.as_mut() {
                if let Err(err) = db.delete_completed() {
                    self.push_error(err.to_string());
                }
            }
        }
    }

    fn render_completed_header(&mut self, ui: &mut Ui, theme_name: &str) {
        let p = palette(theme_name);
        ui.horizontal(|ui| {
            let back_resp = icon_text_button(
                ui,
                "Back",
                ButtonImportance::Medium,
                theme_name,
                icons::paint_arrow_left,
            );
            self.snapshot.completed_back_rect = Some(back_resp.rect);
            if back_resp.clicked() {
                self.active_page = ActivePage::Board;
            }

            ui.add_space(8.0);
            ui.label(
                RichText::new("Completed items")
                    .size(FONT_SIZE_TITLE)
                    .strong()
                    .color(p.foreground),
            );

            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let settings_resp = icon_text_button(
                    ui,
                    "Settings",
                    ButtonImportance::Medium,
                    theme_name,
                    icons::paint_settings,
                );
                self.snapshot.settings_rect = Some(settings_resp.rect);
                if settings_resp.clicked() {
                    self.open_settings_modal();
                }

                if self.platform.supports_pin() {
                    ui.add_space(6.0);
                    self.render_pin_button(ui, theme_name);
                }
            });
        });
    }

    fn render_completed_page(&mut self, ui: &mut Ui, panel_inner_rect: Rect, theme_name: &str) {
        let p = palette(theme_name);
        let Some(db) = self.db.as_ref() else {
            return;
        };
        let items = db.list_completed_items();

        let raw_avail = ui.available_rect_before_wrap();
        let avail_rect = Rect::from_min_max(
            pos2(panel_inner_rect.left(), raw_avail.top()),
            pos2(
                panel_inner_rect.right(),
                panel_inner_rect.bottom().max(raw_avail.top()),
            ),
        );
        self.outer_scroll_rect = avail_rect;
        self.snapshot.outer_scroll_rect = avail_rect;

        if items.is_empty() {
            let mut empty_ui = ui.new_child(egui::UiBuilder::new().max_rect(avail_rect));
            empty_ui.centered_and_justified(|ui| {
                ui.label(
                    RichText::new(
                        "No completed items yet. Check off items to track them here by date.",
                    )
                    .color(p.muted),
                );
            });
            return;
        }

        let mut grouped: BTreeMap<i64, Vec<CompletedItem>> = BTreeMap::new();
        for item in items {
            grouped
                .entry(db.local_completion_day(item.completed_at))
                .or_default()
                .push(item);
        }
        let today = db.local_completion_day(now_utc_ms());

        let mut delete_archived_id: Option<i64> = None;

        let mut child_ui = ui.new_child(egui::UiBuilder::new().max_rect(avail_rect));
        ScrollArea::vertical()
            .id_salt("completed_items_scroll")
            .auto_shrink([false, false])
            .show(&mut child_ui, |ui| {
                ui.set_width(avail_rect.width());
                for (&local_day, day_items) in grouped.iter().rev() {
                    let (year, month, day) = civil_from_days(local_day);
                    let date_long = format_date_long(year, month, day);
                    let date_short = format_date_short(year, month, day);
                    let heading = if local_day == today {
                        format!("Today — {date_long}")
                    } else if local_day == today - 1 {
                        format!("Yesterday — {date_long}")
                    } else {
                        date_long
                    };
                    self.snapshot.completed_date_headers.push(heading.clone());

                    egui::Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0_f32, p.border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(egui::Margin::symmetric(14, 10))
                        .show(ui, |ui| {
                            ui.set_width((ui.available_width()).max(120.0));
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(&heading)
                                        .size(FONT_SIZE_HEADING)
                                        .strong()
                                        .color(p.foreground),
                                );
                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        let count_label = if day_items.len() == 1 {
                                            "1 item".to_string()
                                        } else {
                                            format!("{} items", day_items.len())
                                        };
                                        ui.label(
                                            RichText::new(count_label)
                                                .size(FONT_SIZE_SMALL)
                                                .color(p.muted),
                                        );
                                    },
                                );
                            });

                            ui.add_space(6.0);

                            for (idx, item) in day_items.iter().enumerate() {
                                if idx > 0 {
                                    ui.add_space(4.0);
                                    let (sep_rect, _) = ui.allocate_exact_size(
                                        vec2(ui.available_width(), 1.0),
                                        Sense::hover(),
                                    );
                                    ui.painter().line_segment(
                                        [
                                            pos2(sep_rect.left(), sep_rect.center().y),
                                            pos2(sep_rect.right(), sep_rect.center().y),
                                        ],
                                        Stroke::new(1.0_f32, p.border.gamma_multiply(0.5)),
                                    );
                                    ui.add_space(4.0);
                                }

                                self.snapshot.completed_item_titles.push(item.title.clone());

                                ui.horizontal(|ui| {
                                    let (icon_rect, _) =
                                        ui.allocate_exact_size(vec2(18.0, 18.0), Sense::hover());
                                    icons::paint_check_circle(ui, icon_rect, p.primary);

                                    ui.add_space(4.0);

                                    // Reserve right side for category tag, date, and optional delete button
                                    let delete_space = if item.archived { 28.0 } else { 0.0 };
                                    let cat_label = if item.category_name.is_empty() {
                                        String::new()
                                    } else {
                                        item.category_name.clone()
                                    };

                                    ui.vertical(|ui| {
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(&item.title)
                                                    .size(FONT_SIZE_BODY)
                                                    .color(p.foreground),
                                            )
                                            .wrap(),
                                        );
                                        ui.horizontal(|ui| {
                                            if !item.category_icon.is_empty() {
                                                let (e_rect, _) = ui.allocate_exact_size(
                                                    vec2(14.0, 14.0),
                                                    Sense::hover(),
                                                );
                                                icons::paint_emoji_or_plus(
                                                    ui,
                                                    e_rect,
                                                    &item.category_icon,
                                                    p.muted,
                                                    1.0,
                                                );
                                            }
                                            if !cat_label.is_empty() {
                                                ui.label(
                                                    RichText::new(&cat_label)
                                                        .size(FONT_SIZE_SMALL)
                                                        .color(p.muted),
                                                );
                                                ui.label(
                                                    RichText::new("•")
                                                        .size(FONT_SIZE_SMALL)
                                                        .color(p.muted),
                                                );
                                            }
                                            ui.label(
                                                RichText::new(&date_short)
                                                    .size(FONT_SIZE_SMALL)
                                                    .color(p.muted),
                                            );
                                        });
                                    });

                                    if item.archived {
                                        ui.with_layout(
                                            egui::Layout::right_to_left(egui::Align::Center),
                                            |ui| {
                                                let (btn_rect, _) = ui.allocate_exact_size(
                                                    vec2(delete_space, 28.0),
                                                    Sense::hover(),
                                                );
                                                let del_resp = icon_button_in_rect(
                                                    ui,
                                                    btn_rect,
                                                    Id::new(("delete_completed_item", item.id)),
                                                    ButtonImportance::Low,
                                                    theme_name,
                                                    icons::paint_trash,
                                                );
                                                self.snapshot
                                                    .completed_item_delete_rects
                                                    .push((item.id, del_resp.rect));
                                                if del_resp.clicked() {
                                                    delete_archived_id = Some(item.id);
                                                }
                                            },
                                        );
                                    }
                                });
                            }
                        });

                    ui.add_space(10.0);
                }
            });

        if let Some(id) = delete_archived_id {
            if let Some(db) = self.db.as_mut() {
                if let Err(err) = db.delete_completed_item(id) {
                    self.push_error(err.to_string());
                }
            }
        }
    }

    fn render_category_grid(&mut self, ui: &mut Ui, panel_inner_rect: Rect, theme_name: &str) {
        let p = palette(theme_name);
        let Some(db) = self.db.as_ref() else {
            return;
        };
        let groups = db.list_categories();
        let raw_avail = ui.available_rect_before_wrap();
        let avail_rect = Rect::from_min_max(
            pos2(panel_inner_rect.left(), raw_avail.top()),
            pos2(
                panel_inner_rect.right(),
                panel_inner_rect.bottom().max(raw_avail.top()),
            ),
        );
        self.outer_scroll_rect = avail_rect;
        self.snapshot.outer_scroll_rect = avail_rect;

        // Clean stale drafts & scroll offsets for deleted categories
        self.todo_drafts
            .retain(|id, _| groups.iter().any(|g| g.id == *id));
        self.inner_scroll_offsets
            .retain(|id, _| groups.iter().any(|g| g.id == *id));

        if groups.is_empty() {
            let mut scroll_ui = ui.new_child(egui::UiBuilder::new().max_rect(avail_rect));
            scroll_ui.centered_and_justified(|ui| {
                let resp = ui.label(
                    RichText::new("Create a category to get started.").color(p.muted),
                );
                self.snapshot.empty_categories_rect = Some(resp.rect);
            });
            self.outer_content_height = avail_rect.height();
            self.snapshot.outer_content_height = avail_rect.height();
            return;
        }

        let mut pending_actions: Vec<UiAction> = Vec::new();
        let mut grid_columns = self.grid_columns;
        let mut recorded_grid_width = self.grid_width;
        let mut grid_content_height = 0.0_f32;
        let size_overrides: Vec<CategorySizeOverride> = groups
            .iter()
            .map(|g| {
                let active = self.active_resize.filter(|r| r.category_id == g.id);
                let width = match active {
                    Some(r) if matches!(r.axis, ResizeAxis::Horizontal | ResizeAxis::Both) => {
                        Some(r.current_width)
                    }
                    _ => g.width.map(|w| w as f32),
                };
                let height = match active {
                    Some(r) if matches!(r.axis, ResizeAxis::Vertical | ResizeAxis::Both) => {
                        Some(r.current_height)
                    }
                    _ => g.height.map(|h| h as f32),
                };
                CategorySizeOverride { width, height }
            })
            .collect();

        let scroll_out = ScrollArea::vertical()
            .id_salt("category_grid_scroll")
            .max_width(avail_rect.width())
            .auto_shrink([false, false])
            .vertical_scroll_offset(self.outer_scroll_offset)
            .show(ui, |ui| {
                let grid_width = ui.available_width().min(avail_rect.width()).max(0.0);
                recorded_grid_width = grid_width;
                let grid = if self.pinned {
                    compute_pinned_category_stack(
                        groups.len(),
                        vec2(grid_width, avail_rect.height()),
                        CELL_MIN_HEIGHT,
                        GRID_GAP,
                    )
                } else {
                    compute_category_grid_with_sizes(
                        &size_overrides,
                        vec2(grid_width, avail_rect.height()),
                        vec2(CELL_MIN_WIDTH, CELL_MIN_HEIGHT),
                        GRID_GAP,
                    )
                };
                grid_columns = grid.columns;
                grid_content_height = grid.content_height;

                let (canvas_rect, _) = ui.allocate_exact_size(
                    vec2(grid_width, grid.content_height),
                    Sense::hover(),
                );
                for (idx, group) in groups.iter().enumerate() {
                    let card_rect = grid.rects[idx].translate(canvas_rect.min.to_vec2());
                    self.category_rects.insert(group.id, card_rect);
                    let panel_rects = ui.scope_builder(
                        egui::UiBuilder::new().max_rect(card_rect),
                        |ui| {
                            self.render_category_card(
                                ui,
                                card_rect,
                                group,
                                theme_name,
                                &mut pending_actions,
                            )
                        },
                    );
                    self.snapshot
                        .category_panels
                        .insert(group.id, panel_rects.inner);
                }
            });

        self.grid_columns = grid_columns;
        self.grid_width = recorded_grid_width;
        self.outer_content_height = grid_content_height;
        self.snapshot.outer_content_height = grid_content_height;
        self.outer_scroll_rect = scroll_out.inner_rect;
        self.snapshot.outer_scroll_rect = scroll_out.inner_rect;

        let max_outer =
            (scroll_out.content_size.y - scroll_out.inner_rect.height()).max(0.0);
        self.outer_scroll_offset = scroll_out.state.offset.y.clamp(0.0, max_outer);

        for action in pending_actions {
            self.apply_action(action);
        }
    }

    fn render_category_card(
        &mut self,
        ui: &mut Ui,
        card_rect: Rect,
        group: &crate::store::Category,
        theme_name: &str,
        actions: &mut Vec<UiAction>,
    ) -> CategoryPanelRects {
        let p = palette(theme_name);
        let fill = category_color(&group.color, theme_name);
        let is_resizing = self
            .active_resize
            .is_some_and(|r| r.category_id == group.id);
        let border_stroke = if self.hovered_category == Some(group.id) || is_resizing {
            Stroke::new(2.0_f32, p.primary)
        } else {
            Stroke::new(1.0_f32, p.border)
        };
        ui.painter()
            .rect(card_rect, CornerRadius::same(10), fill, border_stroke, egui::StrokeKind::Inside);

        let right_inset = if self.pinned { 12.0 } else { 16.0 };
        let bottom_inset = if self.pinned { 12.0 } else { 16.0 };
        let inner_rect = Rect::from_min_max(
            pos2(card_rect.left() + 12.0, card_rect.top() + 12.0),
            pos2(
                (card_rect.right() - right_inset).max(card_rect.left() + 12.0),
                (card_rect.bottom() - bottom_inset).max(card_rect.top() + 12.0),
            ),
        );
        let mut card_ui = ui.new_child(egui::UiBuilder::new().max_rect(inner_rect));
        card_ui.set_clip_rect(ui.clip_rect().intersect(card_rect));

        // Title bar
        let header_height = 40.0;
        let header_rect = Rect::from_min_size(
            inner_rect.min,
            vec2(inner_rect.width(), header_height),
        );
        let btn_side = 28.0;
        let btn_gap = 4.0;
        let controls_w = btn_side * 2.0 + btn_gap;

        let handle_rect = Rect::from_min_size(
            pos2(header_rect.left(), header_rect.center().y - btn_side * 0.5),
            vec2(btn_side, btn_side),
        );
        let handle_resp = card_ui
            .interact(handle_rect, Id::new(("cat_drag", group.id)), Sense::drag())
            .on_hover_cursor(CursorIcon::PointingHand);
        let handle_color = if handle_resp.hovered() || handle_resp.dragged() {
            p.foreground
        } else {
            p.muted
        };
        icons::paint_drag_handle(&card_ui, handle_rect, handle_color);
        if handle_resp.drag_started() && self.active_resize.is_none() {
            self.active_drag = Some(DragPayload::Category(group.id));
            self.last_drag_pos = handle_resp.interact_pointer_pos();
        }

        let delete_rect = Rect::from_min_size(
            pos2(
                header_rect.right() - btn_side,
                header_rect.center().y - btn_side * 0.5,
            ),
            vec2(btn_side, btn_side),
        );
        let color_rect = Rect::from_min_size(
            pos2(delete_rect.left() - btn_gap - btn_side, delete_rect.top()),
            vec2(btn_side, btn_side),
        );
        let color_resp = icon_button_in_rect(
            &mut card_ui,
            color_rect,
            Id::new(("cat_color", group.id)),
            ButtonImportance::Low,
            theme_name,
            icons::paint_palette,
        );
        if color_resp.clicked() {
            actions.push(UiAction::OpenColorPicker {
                category_id: group.id,
                selected: group.color.clone(),
            });
        }

        let delete_resp = icon_button_in_rect(
            &mut card_ui,
            delete_rect,
            Id::new(("cat_delete", group.id)),
            ButtonImportance::Low,
            theme_name,
            icons::paint_trash,
        );
        if delete_resp.clicked() {
            actions.push(UiAction::ConfirmDeleteCategory {
                id: group.id,
                name: group.name.clone(),
            });
        }

        // Centered heading between balanced left/right controls
        let heading_left = header_rect.left() + controls_w + 6.0;
        let heading_right = (header_rect.right() - controls_w - 6.0).max(heading_left);
        let heading_avail = Rect::from_min_max(
            pos2(heading_left, header_rect.top()),
            pos2(heading_right, header_rect.bottom()),
        );
        let heading_font = FontId::proportional(FONT_SIZE_HEADING);
        let name_galley = card_ui.fonts(|f| {
            f.layout_no_wrap(group.name.clone(), heading_font.clone(), p.foreground)
        });
        let heading = compute_heading_layout(
            heading_avail,
            vec2(40.0, 40.0),
            name_galley.size().x + 6.0,
            6.0,
        );
        let emoji_resp = emoji_button_in_rect(
            &mut card_ui,
            heading.icon_rect,
            Id::new(("cat_emoji", group.id)),
            &group.icon,
            false,
            theme_name,
        );
        if emoji_resp.clicked() {
            actions.push(UiAction::OpenCategoryEmojiPicker {
                category_id: group.id,
                selected: group.icon.clone(),
            });
        }

        // Render bold category label with ellipsis truncation inside heading.label_rect
        if heading.label_rect.width() > 2.0 {
            let mut label_job = LayoutJob::single_section(
                group.name.clone(),
                TextFormat {
                    font_id: heading_font,
                    color: p.foreground,
                    ..Default::default()
                },
            );
            label_job.wrap = TextWrapping {
                max_width: heading.label_rect.width(),
                max_rows: 1,
                break_anywhere: true,
                overflow_character: Some('…'),
            };
            let truncated = card_ui.fonts(|f| f.layout_job(label_job));
            let text_pos = pos2(
                heading.label_rect.left(),
                heading.label_rect.center().y - truncated.size().y * 0.5,
            );
            card_ui.painter().galley(text_pos, truncated, p.foreground);
        }

        // Advance cursor below header
        card_ui.allocate_rect(header_rect, Sense::hover());
        card_ui.add_space(6.0);

        // Separator line
        let (sep_rect, _) = card_ui.allocate_exact_size(vec2(inner_rect.width(), 1.0), Sense::hover());
        card_ui.painter().line_segment(
            [
                pos2(sep_rect.left(), sep_rect.center().y),
                pos2(sep_rect.right(), sep_rect.center().y),
            ],
            Stroke::new(1.0_f32, p.border),
        );
        card_ui.add_space(8.0);

        // Multiline todo input row
        let draft = self.todo_drafts.entry(group.id).or_default();
        let focus_this = self.focus_todo_entry == Some(group.id);
        if focus_this {
            self.focus_todo_entry = None;
        }

        let add_side = 30.0;
        let spacing = card_ui.spacing().item_spacing.x;
        let entry_outer_width = (inner_rect.width() - add_side - spacing).max(24.0);
        let row_top = card_ui.cursor().top();
        let entry_max_rect = Rect::from_min_max(
            pos2(inner_rect.left(), row_top),
            pos2(
                inner_rect.left() + entry_outer_width,
                inner_rect.bottom().max(row_top),
            ),
        );
        let mut entry_ui = card_ui.new_child(
            egui::UiBuilder::new()
                .max_rect(entry_max_rect)
                .layout(egui::Layout::top_down(egui::Align::Min)),
        );
        entry_ui.set_clip_rect(card_ui.clip_rect().intersect(Rect::from_min_max(
            pos2(inner_rect.left() - 1.0, row_top - 1.0),
            pos2(entry_max_rect.right() + 1.0, inner_rect.bottom().max(row_top)),
        )));
        let entry_id = Id::new(("todo_entry", group.id));
        let (entry_resp, enter_submit) = render_multiline_submit_entry(
            &mut entry_ui,
            entry_id,
            draft,
            "What needs doing?",
            entry_outer_width,
            1,
            focus_this,
        );
        let todo_input_rect = entry_resp.rect;

        let row_height = entry_ui.min_rect().height().max(add_side);
        let add_rect = Rect::from_min_size(
            pos2(inner_rect.right() - add_side, row_top),
            vec2(add_side, row_height),
        );
        let add_resp = icon_button_in_rect(
            &mut card_ui,
            add_rect,
            Id::new(("todo_add_btn", group.id)),
            ButtonImportance::High,
            theme_name,
            icons::paint_plus,
        );
        let todo_add_rect = add_resp.rect;

        if enter_submit || add_resp.clicked() {
            actions.push(UiAction::AddTodo {
                category_id: group.id,
            });
        }

        card_ui.advance_cursor_after_rect(Rect::from_min_size(
            pos2(inner_rect.left(), row_top),
            vec2(inner_rect.width(), row_height),
        ));

        card_ui.add_space(8.0);

        // Scrollable todo list
        let raw_scroll = card_ui.available_rect_before_wrap();
        let scroll_avail = Rect::from_min_max(
            pos2(inner_rect.left(), raw_scroll.top()),
            pos2(inner_rect.right(), inner_rect.bottom().max(raw_scroll.top())),
        );
        self.inner_scroll_rects.insert(group.id, scroll_avail);

        let tree: Vec<(Todo, Vec<Todo>)> = self
            .db
            .as_ref()
            .map(|db| {
                db.list_category_todos(group.id)
                    .into_iter()
                    .map(|item| {
                        let children = db.list_subtodos(item.id);
                        (item, children)
                    })
                    .collect()
            })
            .unwrap_or_default();

        let prev_inner_offset = self
            .inner_scroll_offsets
            .get(&group.id)
            .copied()
            .unwrap_or(0.0);

        let mut row_rects_for_drop = Vec::new();
        let mut todo_rows_snapshot = Vec::new();

        let inner_scroll_out = ScrollArea::vertical()
            .id_salt(("cat_todos_scroll", group.id))
            .max_width(scroll_avail.width())
            .auto_shrink([false, false])
            .vertical_scroll_offset(prev_inner_offset)
            .show(&mut card_ui, |ui| {
                let list_width = ui.available_width().min(scroll_avail.width()).max(1.0);
                if tree.is_empty() {
                    ui.label(
                        RichText::new("No todos yet. Add one above.").color(p.muted),
                    );
                    return;
                }
                for (idx, (item, children)) in tree.iter().enumerate() {
                    if idx > 0 {
                        ui.add_space(4.0);
                    }
                    let has_children = !children.is_empty();
                    let rows = std::iter::once((item, 0.0, has_children))
                        .chain(children.iter().map(|child| (child, SUBTODO_INDENT, false)));
                    for (row_idx, (row_item, indent, row_has_children)) in rows.enumerate() {
                        if row_idx > 0 {
                            ui.add_space(4.0);
                        }
                        let row_rects = self.render_todo_row(
                            ui,
                            list_width,
                            row_item,
                            indent,
                            row_has_children,
                            theme_name,
                            actions,
                        );
                        row_rects_for_drop.push(TodoDropRow {
                            id: row_item.id,
                            rect: row_rects.row_rect,
                            parent_id: row_item.parent_id,
                        });
                        todo_rows_snapshot.push((row_item.id, row_rects));
                    }
                }
            });

        if let (Some(DragPayload::Todo(dragged_id)), Some(pointer_pos)) =
            (self.active_drag, self.last_drag_pos)
        {
            if self.hovered_category == Some(group.id) {
                let dragging_has_children = self
                    .db
                    .as_ref()
                    .is_some_and(|db| db.has_children(dragged_id));
                let target = compute_nested_todo_drop(
                    &row_rects_for_drop,
                    dragged_id,
                    dragging_has_children,
                    pointer_pos,
                    scroll_avail.left() + SUBTODO_INDENT,
                );
                paint_todo_drop_indicator(
                    &card_ui,
                    inner_scroll_out.inner_rect,
                    scroll_avail,
                    &row_rects_for_drop,
                    dragged_id,
                    target,
                    p.primary,
                );
            }
        }

        let max_inner =
            (inner_scroll_out.content_size.y - inner_scroll_out.inner_rect.height()).max(0.0);
        self.inner_content_heights
            .insert(group.id, inner_scroll_out.content_size.y);
        self.inner_scroll_offsets.insert(
            group.id,
            inner_scroll_out.state.offset.y.clamp(0.0, max_inner),
        );
        self.todo_row_rects.insert(group.id, row_rects_for_drop);

        let (resize_handle_rect, width_resize_handle_rect, corner_resize_handle_rect) = if self.pinned {
            (None, None, None)
        } else {
            let clip_rect = ui.clip_rect().intersect(card_rect);
            let active_axis = self
                .active_resize
                .filter(|r| r.category_id == group.id)
                .map(|r| r.axis);
            let max_drag_width = self.grid_width.clamp(CELL_MIN_WIDTH, CELL_MAX_WIDTH);

            let start_resize = |axis: ResizeAxis, resp: &Response, fallback: Pos2| {
                let pointer_pos = resp.interact_pointer_pos();
                let start_pointer = ui
                    .ctx()
                    .input(|i| i.pointer.press_origin())
                    .or(pointer_pos)
                    .unwrap_or(fallback);
                let start_width = card_rect.width().clamp(CELL_MIN_WIDTH, max_drag_width);
                let start_height = card_rect.height();
                let delta = pointer_pos.map(|p| p - start_pointer).unwrap_or(Vec2::ZERO);
                let current_width = match axis {
                    ResizeAxis::Horizontal | ResizeAxis::Both => {
                        (start_width + delta.x).clamp(CELL_MIN_WIDTH, max_drag_width)
                    }
                    ResizeAxis::Vertical => start_width,
                };
                let current_height = match axis {
                    ResizeAxis::Vertical | ResizeAxis::Both => {
                        (start_height + delta.y).clamp(CELL_MIN_HEIGHT, CELL_MAX_HEIGHT)
                    }
                    ResizeAxis::Horizontal => start_height,
                };
                let moved = match axis {
                    ResizeAxis::Vertical => delta.y.abs() >= 1.0,
                    ResizeAxis::Horizontal => delta.x.abs() >= 1.0,
                    ResizeAxis::Both => delta.x.abs() >= 1.0 || delta.y.abs() >= 1.0,
                };
                ActiveCategoryResize {
                    category_id: group.id,
                    axis,
                    start_pointer,
                    start_outer_scroll: self.outer_scroll_offset,
                    start_width,
                    start_height,
                    current_width,
                    current_height,
                    moved,
                }
            };

            let handle_rect = Rect::from_min_max(
                pos2(card_rect.left() + 12.0, card_rect.bottom() - 14.0),
                pos2(card_rect.right() - 16.0, card_rect.bottom()),
            );
            let resize_resp = ui
                .interact(
                    handle_rect,
                    Id::new(("cat_resize", group.id)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::ResizeVertical)
                .on_hover_text("Drag to resize height · Double-click to reset");
            let grip_color = if matches!(active_axis, Some(ResizeAxis::Vertical | ResizeAxis::Both)) {
                p.primary
            } else if resize_resp.hovered() {
                p.foreground
            } else {
                p.border
            };
            paint_resize_grip(ui, clip_rect, handle_rect, grip_color);

            if resize_resp.double_clicked() {
                if active_axis.is_some() {
                    self.active_resize = None;
                    self.last_resize_pos = None;
                }
                actions.push(UiAction::SetCategoryHeight {
                    id: group.id,
                    height: None,
                });
            } else if resize_resp.drag_started() && self.active_drag.is_none() {
                self.last_resize_pos = resize_resp.interact_pointer_pos();
                self.active_resize = Some(start_resize(
                    ResizeAxis::Vertical,
                    &resize_resp,
                    pos2(card_rect.center().x, card_rect.bottom()),
                ));
            }

            let width_handle_rect = Rect::from_min_max(
                pos2(card_rect.right() - 14.0, card_rect.top() + 12.0),
                pos2(card_rect.right(), card_rect.bottom() - 16.0),
            );
            let width_resp = ui
                .interact(
                    width_handle_rect,
                    Id::new(("cat_resize_w", group.id)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::ResizeHorizontal)
                .on_hover_text("Drag to resize width · Double-click to reset");
            let width_grip_color =
                if matches!(active_axis, Some(ResizeAxis::Horizontal | ResizeAxis::Both)) {
                    p.primary
                } else if width_resp.hovered() {
                    p.foreground
                } else {
                    p.border
                };
            paint_vertical_resize_grip(ui, clip_rect, width_handle_rect, width_grip_color);

            if width_resp.double_clicked() {
                if active_axis.is_some() {
                    self.active_resize = None;
                    self.last_resize_pos = None;
                }
                actions.push(UiAction::SetCategoryWidth {
                    id: group.id,
                    width: None,
                });
            } else if width_resp.drag_started() && self.active_drag.is_none() {
                self.last_resize_pos = width_resp.interact_pointer_pos();
                self.active_resize = Some(start_resize(
                    ResizeAxis::Horizontal,
                    &width_resp,
                    pos2(card_rect.right(), card_rect.center().y),
                ));
            }

            let corner_handle_rect = Rect::from_min_max(
                pos2(card_rect.right() - 16.0, card_rect.bottom() - 16.0),
                pos2(card_rect.right(), card_rect.bottom()),
            );
            let corner_resp = ui
                .interact(
                    corner_handle_rect,
                    Id::new(("cat_resize_corner", group.id)),
                    Sense::click_and_drag(),
                )
                .on_hover_cursor(CursorIcon::ResizeNwSe)
                .on_hover_text("Drag to resize · Double-click to reset size");
            let corner_grip_color = if active_axis == Some(ResizeAxis::Both) {
                p.primary
            } else if corner_resp.hovered() {
                p.foreground
            } else {
                p.border
            };
            paint_corner_resize_grip(ui, clip_rect, corner_handle_rect, corner_grip_color);

            if corner_resp.double_clicked() {
                if active_axis.is_some() {
                    self.active_resize = None;
                    self.last_resize_pos = None;
                }
                actions.push(UiAction::SetCategorySize {
                    id: group.id,
                    width: None,
                    height: None,
                });
            } else if corner_resp.drag_started() && self.active_drag.is_none() {
                self.last_resize_pos = corner_resp.interact_pointer_pos();
                self.active_resize = Some(start_resize(
                    ResizeAxis::Both,
                    &corner_resp,
                    card_rect.max,
                ));
            }

            (
                Some(handle_rect),
                Some(width_handle_rect),
                Some(corner_handle_rect),
            )
        };

        CategoryPanelRects {
            card_rect,
            handle_rect,
            emoji_rect: emoji_resp.rect,
            label_rect: heading.label_rect,
            heading_avail_rect: heading_avail,
            color_rect,
            delete_rect,
            todo_input_rect,
            todo_add_rect,
            scroll_rect: scroll_avail,
            content_height: inner_scroll_out.content_size.y,
            resize_handle_rect,
            width_resize_handle_rect,
            corner_resize_handle_rect,
            todo_rows: todo_rows_snapshot,
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn render_todo_row(
        &mut self,
        ui: &mut Ui,
        row_width: f32,
        item: &Todo,
        indent: f32,
        has_children: bool,
        theme_name: &str,
        actions: &mut Vec<UiAction>,
    ) -> TodoRowRects {
        let p = palette(theme_name);
        let handle_side = 22.0;
        let check_side = 20.0;
        let btn_side = 26.0;
        let gap = 6.0;
        let left_width = handle_side + gap + check_side;
        let right_width = btn_side * 3.0 + 8.0;
        let content_width = (row_width - indent).max(1.0);
        let title_width = (content_width - left_width - right_width - 2.0 * gap).max(1.0);
        let inner_pad_x = 4.0;
        let inner_pad_y = 4.0;
        let wrap_width = (title_width - inner_pad_x * 2.0).max(1.0);

        let ink = if item.done { p.muted } else { p.foreground };
        let font_id = FontId::proportional(FONT_SIZE_BODY);
        let galley = layout_todo_galley(ui, &item.title, wrap_width, font_id, ink);
        let required_title_height = galley.size().y + inner_pad_y * 2.0;
        let row_height = handle_side
            .max(check_side)
            .max(btn_side)
            .max(required_title_height);

        let (row_rect, _) = ui.allocate_exact_size(vec2(row_width, row_height), Sense::hover());
        let content_left = row_rect.left() + indent;
        let highlight_rect = Rect::from_min_max(pos2(content_left, row_rect.top()), row_rect.max);

        let highlight_fill = if item.high_priority {
            let highlight = priority_highlight_colors(theme_name);
            ui.painter().rect(
                highlight_rect,
                CornerRadius::same(6),
                highlight.fill,
                Stroke::new(1.0_f32, highlight.border),
                egui::StrokeKind::Inside,
            );
            Some(highlight.fill)
        } else {
            if has_children {
                ui.painter().rect_filled(
                    row_rect,
                    CornerRadius::same(6),
                    p.foreground.gamma_multiply(0.07),
                );
            }
            None
        };
        if indent > 0.0 {
            // Guide line under the parent todo's drag handle, joining nested rows.
            let x = row_rect.left() + handle_side * 0.5;
            ui.painter().line_segment(
                [pos2(x, row_rect.top() - 4.0), pos2(x, row_rect.bottom())],
                Stroke::new(1.5_f32, p.border),
            );
        }

        let handle_rect = Rect::from_min_size(
            pos2(content_left, row_rect.center().y - handle_side * 0.5),
            vec2(handle_side, handle_side),
        );
        let handle_resp = ui
            .interact(handle_rect, Id::new(("todo_drag", item.id)), Sense::drag())
            .on_hover_cursor(CursorIcon::PointingHand);
        let handle_color = if handle_resp.hovered() || handle_resp.dragged() {
            p.foreground
        } else {
            p.muted
        };
        icons::paint_drag_handle(ui, handle_rect, handle_color);
        if handle_resp.drag_started() && self.active_resize.is_none() {
            self.active_drag = Some(DragPayload::Todo(item.id));
            self.last_drag_pos = handle_resp.interact_pointer_pos();
        }

        let checkbox_rect = Rect::from_min_size(
            pos2(
                handle_rect.right() + gap,
                row_rect.center().y - check_side * 0.5,
            ),
            vec2(check_side, check_side),
        );
        let check_resp = todo_checkbox(ui, checkbox_rect, Id::new(("todo_check", item.id)), item.done, theme_name);
        if check_resp.clicked() {
            actions.push(UiAction::SetTodoDone {
                id: item.id,
                done: !item.done,
            });
        }

        let title_rect = Rect::from_min_size(
            pos2(checkbox_rect.right() + gap, row_rect.top()),
            vec2(title_width, row_height),
        );
        let title_resp = ui
            .interact(title_rect, Id::new(("todo_title", item.id)), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand);
        let metrics = paint_todo_title(
            ui,
            title_rect,
            inner_pad_x,
            inner_pad_y,
            galley,
            required_title_height,
            item.done,
            ink,
        );
        self.snapshot.title_metrics.insert(item.id, metrics);
        if title_resp.clicked() {
            actions.push(UiAction::SetTodoDone {
                id: item.id,
                done: !item.done,
            });
        }

        let delete_rect = Rect::from_min_size(
            pos2(
                row_rect.right() - btn_side,
                row_rect.center().y - btn_side * 0.5,
            ),
            vec2(btn_side, btn_side),
        );
        let edit_rect = Rect::from_min_size(
            pos2(delete_rect.left() - 4.0 - btn_side, delete_rect.top()),
            vec2(btn_side, btn_side),
        );
        let priority_rect = Rect::from_min_size(
            pos2(edit_rect.left() - 4.0 - btn_side, edit_rect.top()),
            vec2(btn_side, btn_side),
        );

        let priority_resp = ui
            .interact(
                priority_rect,
                Id::new(("todo_priority", item.id)),
                Sense::click(),
            )
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text(if item.high_priority {
                "Remove high priority"
            } else {
                "Mark as high priority"
            });
        let (priority_bg, priority_fg) = if item.high_priority {
            let highlight = priority_highlight_colors(theme_name);
            let bg = if priority_resp.hovered() {
                Color32::from_rgba_unmultiplied(
                    highlight.icon.r(),
                    highlight.icon.g(),
                    highlight.icon.b(),
                    44,
                )
            } else {
                Color32::TRANSPARENT
            };
            (bg, highlight.icon)
        } else {
            let (bg, fg, _) = button_colors(
                ButtonImportance::Low,
                priority_resp.hovered(),
                false,
                theme_name,
            );
            (bg, fg)
        };
        ui.painter().rect(
            priority_rect,
            CornerRadius::same(6),
            priority_bg,
            Stroke::NONE,
            egui::StrokeKind::Middle,
        );
        let priority_icon_side = priority_rect.width().min(priority_rect.height()) * 0.68;
        let priority_icon_rect = Rect::from_center_size(
            priority_rect.center(),
            vec2(priority_icon_side, priority_icon_side),
        );
        icons::paint_priority_flag(ui, priority_icon_rect, priority_fg, item.high_priority);
        if priority_resp.clicked() {
            actions.push(UiAction::SetTodoPriority {
                id: item.id,
                high_priority: !item.high_priority,
            });
        }

        let edit_resp = icon_button_in_rect(
            ui,
            edit_rect,
            Id::new(("todo_edit", item.id)),
            ButtonImportance::Low,
            theme_name,
            icons::paint_edit,
        );
        if edit_resp.clicked() {
            actions.push(UiAction::OpenEditTodo { todo: item.clone() });
        }

        let delete_resp = icon_button_in_rect(
            ui,
            delete_rect,
            Id::new(("todo_del", item.id)),
            ButtonImportance::Low,
            theme_name,
            icons::paint_trash,
        );
        if delete_resp.clicked() {
            let child_count = self
                .db
                .as_ref()
                .map(|db| db.list_subtodos(item.id).len())
                .unwrap_or(0);
            if child_count > 0 {
                actions.push(UiAction::ConfirmDeleteTodoWithChildren {
                    id: item.id,
                    name: item.title.clone(),
                    child_count,
                });
            } else {
                actions.push(UiAction::DeleteTodo { id: item.id });
            }
        }

        TodoRowRects {
            row_rect,
            handle_rect,
            checkbox_rect,
            title_rect,
            priority_rect,
            edit_rect,
            delete_rect,
            indent,
            has_children,
            parent_id: item.parent_id,
            high_priority: item.high_priority,
            highlight_fill,
        }
    }

    fn apply_action(&mut self, action: UiAction) {
        match action {
            UiAction::ConfirmDeleteTodoWithChildren {
                id,
                name,
                child_count,
            } => {
                let noun = if child_count == 1 {
                    "sub-item"
                } else {
                    "sub-items"
                };
                self.push_modal(Modal::Confirm {
                    title: "Delete todo?".into(),
                    message: format!(
                        "Delete {name} and its {child_count} {noun}? This cannot be undone."
                    ),
                    kind: ConfirmKind::DeleteTodoWithChildren(id),
                });
            }
            UiAction::AddTodo { category_id } => {
                let text = self.todo_drafts.get(&category_id).cloned().unwrap_or_default();
                let Some(db) = self.db.as_mut() else {
                    return;
                };
                match db.add_in_category(&text, category_id) {
                    Ok(_) => {
                        self.todo_drafts.insert(category_id, String::new());
                        self.focus_todo_entry = Some(category_id);
                    }
                    Err(err) => self.push_error(err.to_string()),
                }
            }
            UiAction::SetTodoDone { id, done } => {
                let Some(db) = self.db.as_mut() else {
                    return;
                };
                if let Err(err) = db.set_done(id, done) {
                    self.push_error(err.to_string());
                }
            }
            UiAction::SetTodoPriority { id, high_priority } => {
                let Some(db) = self.db.as_mut() else {
                    return;
                };
                if let Err(err) = db.set_high_priority(id, high_priority) {
                    self.push_error(err.to_string());
                }
            }
            UiAction::DeleteTodo { id } => {
                let Some(db) = self.db.as_mut() else {
                    return;
                };
                if let Err(err) = db.delete(id) {
                    self.push_error(err.to_string());
                }
            }
            UiAction::OpenEditTodo { todo } => {
                self.push_modal(Modal::EditTodo {
                    todo_id: todo.id,
                    draft: todo.title,
                    request_focus: true,
                });
            }
            UiAction::OpenCategoryEmojiPicker {
                category_id,
                selected,
            } => {
                self.push_modal(Modal::EmojiPicker {
                    selected,
                    target: EmojiTarget::Category(category_id),
                });
            }
            UiAction::OpenColorPicker {
                category_id,
                selected,
            } => {
                self.push_modal(Modal::ColorPicker {
                    category_id,
                    selected,
                });
            }
            UiAction::ConfirmDeleteCategory { id, name } => {
                self.push_modal(Modal::Confirm {
                    title: "Delete category?".into(),
                    message: format!(
                        "Delete {name} and all its todos? This cannot be undone."
                    ),
                    kind: ConfirmKind::DeleteCategory(id),
                });
            }
            UiAction::SetCategoryWidth { id, width } => {
                let Some(db) = self.db.as_mut() else {
                    return;
                };
                if let Err(err) = db.set_category_width(id, width) {
                    self.push_error(err.to_string());
                }
            }
            UiAction::SetCategoryHeight { id, height } => {
                let Some(db) = self.db.as_mut() else {
                    return;
                };
                if let Err(err) = db.set_category_height(id, height) {
                    self.push_error(err.to_string());
                }
            }
            UiAction::SetCategorySize { id, width, height } => {
                let Some(db) = self.db.as_mut() else {
                    return;
                };
                if let Err(err) = db.set_category_size(id, width, height) {
                    self.push_error(err.to_string());
                }
            }
        }
    }

    fn render_modals(&mut self, ctx: &egui::Context, theme_name: &str) {
        if self.modals.is_empty() {
            return;
        }
        let p = palette(theme_name);
        let modal_count = self.modals.len();
        let mut next_action: Option<ModalResult> = None;

        for idx in 0..modal_count {
            let is_top = idx + 1 == modal_count;
            let (modal_id, mut modal) = self.modals[idx].clone();
            let backdrop = if idx == 0 {
                Color32::from_black_alpha(128)
            } else {
                Color32::from_black_alpha(48)
            };

            egui::Modal::new(Id::new(("scrivi_modal", modal_id)))
                .backdrop_color(backdrop)
                .frame(egui::Frame::NONE)
                .show(ctx, |ui| {
                    ui.add_enabled_ui(is_top, |ui| {
                        let frame = egui::Frame::new()
                            .fill(p.overlay)
                            .stroke(Stroke::new(1.0_f32, p.border))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(16)
                            .shadow(egui::epaint::Shadow {
                                offset: [0, 8],
                                blur: 20,
                                spread: 0,
                                color: Color32::from_black_alpha(96),
                            });

                        let frame_out = frame.show(ui, |ui| {
                            let max_modal_width = (ctx.screen_rect().width() - 56.0).max(200.0);
                            ui.set_max_width(max_modal_width);
                            self.render_single_modal(
                                ui,
                                &mut modal,
                                is_top,
                                max_modal_width,
                                theme_name,
                                &mut next_action,
                            )
                        });
                        if is_top {
                            self.snapshot.modal_rect = Some(frame_out.response.rect);
                        }
                    });
                });
            self.modals[idx].1 = modal;
        }

        if let Some(action) = next_action {
            self.apply_modal_result(ctx, action);
        }
    }

    fn render_single_modal(
        &mut self,
        ui: &mut Ui,
        modal: &mut Modal,
        is_top: bool,
        max_modal_width: f32,
        theme_name: &str,
        out: &mut Option<ModalResult>,
    ) {
        let p = palette(theme_name);
        match modal {
            Modal::Error {
                message,
                close_app_on_ok,
            } => {
                ui.set_min_width(340.0_f32.min(max_modal_width));
                ui.set_max_width(440.0_f32.min(max_modal_width));
                if is_top {
                    self.snapshot.modal_title = Some("Error".into());
                    self.snapshot.modal_message = Some(message.clone());
                }
                ui.horizontal(|ui| {
                    let (icon_rect, _) = ui.allocate_exact_size(vec2(22.0, 22.0), Sense::hover());
                    icons::paint_error_badge(ui, icon_rect, Color32::from_rgb(225, 85, 95));
                    ui.label(RichText::new("Error").size(FONT_SIZE_HEADING).strong().color(p.foreground));
                });
                ui.add_space(8.0);
                ui.add(
                    egui::Label::new(RichText::new(message.as_str()).color(p.foreground)).wrap(),
                );
                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let ok = text_button(ui, "OK", ButtonImportance::Medium, theme_name);
                    if is_top {
                        self.snapshot.modal_buttons.push(("OK".into(), ok.rect));
                    }
                    if ok.clicked() {
                        *out = Some(ModalResult::CloseTop {
                            close_app: *close_app_on_ok,
                        });
                    }
                });
            }
            Modal::Confirm {
                title,
                message,
                kind,
            } => {
                ui.set_min_width(340.0_f32.min(max_modal_width));
                ui.set_max_width(440.0_f32.min(max_modal_width));
                if is_top {
                    self.snapshot.modal_title = Some(title.clone());
                    self.snapshot.modal_message = Some(message.clone());
                }
                ui.label(RichText::new(title.as_str()).size(FONT_SIZE_HEADING).strong().color(p.foreground));
                ui.add_space(8.0);
                ui.add(
                    egui::Label::new(RichText::new(message.as_str()).color(p.foreground)).wrap(),
                );
                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let yes = text_button(ui, "Yes", ButtonImportance::High, theme_name);
                    ui.add_space(6.0);
                    let no = text_button(ui, "No", ButtonImportance::Medium, theme_name);
                    if is_top {
                        self.snapshot.modal_buttons.push(("Yes".into(), yes.rect));
                        self.snapshot.modal_buttons.push(("No".into(), no.rect));
                    }
                    if yes.clicked() {
                        *out = Some(ModalResult::ConfirmYes(kind.clone()));
                    } else if no.clicked() {
                        *out = Some(ModalResult::ConfirmNo(kind.clone()));
                    }
                });
            }
            Modal::EmojiPicker { selected, target } => {
                if is_top {
                    self.snapshot.modal_title = Some("Category emoji".into());
                }
                ui.label(
                    RichText::new("Category emoji")
                        .size(FONT_SIZE_HEADING)
                        .strong()
                        .color(p.foreground),
                );
                ui.add_space(10.0);

                let cols = 6usize;
                let max_emoji_scroll_h = (ui.ctx().screen_rect().height() - 160.0).max(120.0);
                ScrollArea::vertical()
                    .id_salt("emoji_picker_scroll")
                    .max_height(max_emoji_scroll_h)
                    .show(ui, |ui| {
                        for row in CATEGORY_EMOJIS.chunks(cols) {
                            ui.horizontal(|ui| {
                                for &emoji in row {
                                    let resp = emoji_button(
                                        ui,
                                        emoji,
                                        selected == emoji,
                                        vec2(48.0, 48.0),
                                        theme_name,
                                    );
                                    if is_top {
                                        self.snapshot
                                            .modal_emoji_rects
                                            .push((emoji.to_string(), resp.rect));
                                    }
                                    if resp.clicked() {
                                        *out = Some(ModalResult::PickEmoji {
                                            target: target.clone(),
                                            emoji: emoji.to_string(),
                                        });
                                    }
                                }
                            });
                            ui.add_space(4.0);
                        }
                    });

                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cancel = text_button(ui, "Cancel", ButtonImportance::Medium, theme_name);
                    ui.add_space(6.0);
                    let no_icon = text_button(ui, "No icon", ButtonImportance::Medium, theme_name);
                    if is_top {
                        self.snapshot
                            .modal_buttons
                            .push(("Cancel".into(), cancel.rect));
                        self.snapshot
                            .modal_buttons
                            .push(("No icon".into(), no_icon.rect));
                    }
                    if cancel.clicked() {
                        *out = Some(ModalResult::CloseTop { close_app: false });
                    } else if no_icon.clicked() {
                        *out = Some(ModalResult::PickEmoji {
                            target: target.clone(),
                            emoji: String::new(),
                        });
                    }
                });
            }
            Modal::ColorPicker {
                category_id,
                selected,
            } => {
                ui.set_min_width(260.0_f32.min(max_modal_width));
                if is_top {
                    self.snapshot.modal_title = Some("Category color".into());
                }
                ui.label(
                    RichText::new("Category color")
                        .size(FONT_SIZE_HEADING)
                        .strong()
                        .color(p.foreground),
                );
                ui.add_space(10.0);

                for row in CATEGORY_COLORS.chunks(2) {
                    ui.horizontal(|ui| {
                        for &name in row {
                            let value = if name == "Default" { "" } else { name };
                            let importance = if selected == value {
                                ButtonImportance::High
                            } else {
                                ButtonImportance::Medium
                            };
                            let resp =
                                text_button_sized(ui, name, vec2(124.0, 36.0), importance, theme_name);
                            if is_top {
                                self.snapshot
                                    .modal_buttons
                                    .push((name.to_string(), resp.rect));
                            }
                            if resp.clicked() {
                                *out = Some(ModalResult::PickColor {
                                    category_id: *category_id,
                                    color: value.to_string(),
                                });
                            }
                        }
                    });
                    ui.add_space(4.0);
                }

                ui.add_space(8.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let cancel = text_button(ui, "Cancel", ButtonImportance::Medium, theme_name);
                    if is_top {
                        self.snapshot
                            .modal_buttons
                            .push(("Cancel".into(), cancel.rect));
                    }
                    if cancel.clicked() {
                        *out = Some(ModalResult::CloseTop { close_app: false });
                    }
                });
            }
            Modal::EditTodo {
                todo_id,
                draft,
                request_focus,
            } => {
                let modal_width = max_modal_width.clamp(240.0, 568.0);
                ui.set_max_width(modal_width);
                ui.set_min_size(vec2(modal_width, 288.0));
                if is_top {
                    self.snapshot.modal_title = Some("Edit todo".into());
                }
                ui.label(
                    RichText::new("Edit todo")
                        .size(FONT_SIZE_HEADING)
                        .strong()
                        .color(p.foreground),
                );
                ui.add_space(10.0);

                let focus_now = *request_focus;
                *request_focus = false;
                let (entry_resp, enter_submit) = render_multiline_submit_entry(
                    ui,
                    Id::new(("edit_todo_input", *todo_id)),
                    draft,
                    "What needs doing?",
                    modal_width,
                    6,
                    focus_now,
                );
                if is_top {
                    self.snapshot.modal_input_rect = Some(entry_resp.rect);
                }

                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let save = text_button(ui, "Save", ButtonImportance::High, theme_name);
                    ui.add_space(6.0);
                    let cancel = text_button(ui, "Cancel", ButtonImportance::Medium, theme_name);
                    if is_top {
                        self.snapshot.modal_buttons.push(("Save".into(), save.rect));
                        self.snapshot
                            .modal_buttons
                            .push(("Cancel".into(), cancel.rect));
                    }
                    if (is_top && enter_submit) || save.clicked() {
                        *out = Some(ModalResult::SaveTodoEdit {
                            todo_id: *todo_id,
                            title: draft.clone(),
                        });
                    } else if cancel.clicked() {
                        *out = Some(ModalResult::CloseTop { close_app: false });
                    }
                });
            }
            Modal::Settings {
                startup_checked,
                startup_disabled,
                theme_popup_open,
                sync_token_draft,
                sync_gist_draft,
            } => {
                ui.set_min_width(340.0_f32.min(max_modal_width));
                if is_top {
                    self.snapshot.modal_title = Some("Settings".into());
                }
                ui.label(
                    RichText::new("Settings")
                        .size(FONT_SIZE_HEADING)
                        .strong()
                        .color(p.foreground),
                );
                ui.add_space(10.0);

                let max_settings_scroll = (ui.ctx().screen_rect().height() - 150.0).max(200.0);
                ScrollArea::vertical()
                    .id_salt("settings_modal_scroll")
                    .max_height(max_settings_scroll)
                    .show(ui, |ui| {
                        ui.label(RichText::new("App theme").color(p.foreground));
                        ui.add_space(4.0);

                        let current_theme = self.current_theme_name().to_string();
                        let combo_resp = text_button_sized(
                            ui,
                            &format!("{current_theme}  ▾"),
                            vec2(220.0, 36.0),
                            ButtonImportance::Medium,
                            theme_name,
                        );
                        if is_top {
                            self.snapshot.modal_theme_combo_rect = Some(combo_resp.rect);
                        }
                        if combo_resp.clicked() {
                            *theme_popup_open = !*theme_popup_open;
                        }

                        if *theme_popup_open {
                            ui.add_space(4.0);
                            egui::Frame::new()
                                .fill(p.surface)
                                .stroke(Stroke::new(1.0_f32, p.border))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(6)
                                .show(ui, |ui| {
                                    for &opt in APP_THEMES {
                                        let imp = if opt == current_theme {
                                            ButtonImportance::High
                                        } else {
                                            ButtonImportance::Low
                                        };
                                        let r = text_button_sized(
                                            ui,
                                            opt,
                                            vec2(208.0, 32.0),
                                            imp,
                                            theme_name,
                                        );
                                        if is_top {
                                            self.snapshot
                                                .modal_theme_items
                                                .push((opt.to_string(), r.rect));
                                        }
                                        if r.clicked() {
                                            *theme_popup_open = false;
                                            *out = Some(ModalResult::SelectTheme(opt.to_string()));
                                        }
                                    }
                                });
                        }

                        if self.platform.supports_startup() {
                            ui.add_space(12.0);
                            let mut checked = *startup_checked;
                            let check_resp = ui.horizontal(|ui| {
                                let (box_rect, _) =
                                    ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                                let mut full_rect = box_rect;
                                let resp = ui.add_enabled_ui(!*startup_disabled, |ui| {
                                    let label_resp = ui.add(
                                        egui::Label::new(
                                            RichText::new("Start Scrivi when I sign in").color(
                                                if *startup_disabled {
                                                    p.muted
                                                } else {
                                                    p.foreground
                                                },
                                            ),
                                        )
                                        .sense(Sense::click()),
                                    );
                                    full_rect = box_rect.union(label_resp.rect);
                                    let check_id = Id::new("settings_startup_check");
                                    let box_resp = todo_checkbox_enabled(
                                        ui,
                                        box_rect,
                                        check_id,
                                        checked,
                                        !*startup_disabled,
                                        theme_name,
                                    );
                                    let clicked = box_resp.clicked() || label_resp.clicked();
                                    if label_resp.hovered() && !*startup_disabled {
                                        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
                                    }
                                    clicked
                                });
                                if resp.inner {
                                    checked = !checked;
                                }
                                (full_rect, resp.inner)
                            });
                            if is_top {
                                self.snapshot.modal_startup_check_rect = Some(check_resp.inner.0);
                                self.snapshot.modal_startup_disabled = *startup_disabled;
                                self.snapshot.modal_startup_checked = *startup_checked;
                            }
                            if check_resp.inner.1 && !*startup_disabled {
                                *out = Some(ModalResult::ToggleStartup(checked));
                            }
                        }

                        ui.add_space(12.0);
                        ui.separator();
                        ui.add_space(8.0);
                        ui.label(
                            RichText::new("Cloud Sync (GitHub Gist)")
                                .strong()
                                .color(p.foreground),
                        );
                        ui.add_space(4.0);

                        let sync_config = self.db.as_ref().and_then(MemoryDb::sync_config);
                        if let Some(cfg) = sync_config {
                            let status_text = match &self.sync_status {
                                SyncStatus::Disabled => "Disabled".to_string(),
                                SyncStatus::Idle {
                                    last_synced_ms: Some(_),
                                } => "Synced".to_string(),
                                SyncStatus::Idle {
                                    last_synced_ms: None,
                                } => "Connected".to_string(),
                                SyncStatus::Syncing => "Syncing...".to_string(),
                                SyncStatus::Error(err) => format!("Sync error: {err}"),
                            };
                            if is_top {
                                self.snapshot.modal_sync_status = Some(status_text.clone());
                            }
                            let status_color = if matches!(self.sync_status, SyncStatus::Error(_)) {
                                Color32::from_rgb(225, 85, 95)
                            } else {
                                p.muted
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(format!(
                                        "Status: {status_text} · Gist: {}",
                                        cfg.gist_id
                                    ))
                                    .size(FONT_SIZE_SMALL)
                                    .color(status_color),
                                )
                                .wrap(),
                            );
                            ui.add_space(8.0);
                            ui.horizontal_wrapped(|ui| {
                                let sync_now = text_button(
                                    ui,
                                    "Sync now",
                                    ButtonImportance::Medium,
                                    theme_name,
                                );
                                let pair_btn = text_button(
                                    ui,
                                    "Pair Phone (QR)",
                                    ButtonImportance::High,
                                    theme_name,
                                );
                                let disconnect = text_button(
                                    ui,
                                    "Disconnect",
                                    ButtonImportance::Medium,
                                    theme_name,
                                );
                                if is_top {
                                    self.snapshot
                                        .modal_buttons
                                        .push(("Sync now".into(), sync_now.rect));
                                    self.snapshot
                                        .modal_buttons
                                        .push(("Pair Phone (QR)".into(), pair_btn.rect));
                                    self.snapshot
                                        .modal_buttons
                                        .push(("Disconnect".into(), disconnect.rect));
                                }
                                if sync_now.clicked() {
                                    *out = Some(ModalResult::SyncNow);
                                } else if pair_btn.clicked() {
                                    *out = Some(ModalResult::OpenPairPhone);
                                } else if disconnect.clicked() {
                                    *out = Some(ModalResult::ConfirmDisconnectSync);
                                }
                            });
                        } else {
                            if is_top {
                                self.snapshot.modal_sync_status = Some("Not connected".into());
                            }
                            ui.add(
                                egui::Label::new(
                                    RichText::new(
                                        "Create a GitHub token with only the 'gist' scope to sync with Android.",
                                    )
                                    .size(FONT_SIZE_SMALL)
                                    .color(p.muted),
                                )
                                .wrap(),
                            );
                            ui.add_space(6.0);
                            let input_w = (ui.available_width() - SINGLELINE_TEXTBOX_MARGIN.sum().x)
                                .clamp(180.0, 340.0);
                            let token_out = TextEdit::singleline(sync_token_draft)
                                .id(Id::new("settings_sync_token"))
                                .password(true)
                                .font(FontId::proportional(FONT_SIZE_BODY))
                                .hint_text("GitHub token (gist scope)")
                                .desired_width(input_w)
                                .margin(SINGLELINE_TEXTBOX_MARGIN)
                                .show(ui);
                            ui.add_space(6.0);
                            let gist_out = TextEdit::singleline(sync_gist_draft)
                                .id(Id::new("settings_sync_gist"))
                                .font(FontId::proportional(FONT_SIZE_BODY))
                                .hint_text("Existing Gist ID (optional)")
                                .desired_width(input_w)
                                .margin(SINGLELINE_TEXTBOX_MARGIN)
                                .show(ui);
                            if is_top {
                                self.snapshot.modal_sync_token_rect = Some(token_out.response.rect);
                                self.snapshot.modal_sync_gist_rect = Some(gist_out.response.rect);
                            }
                            ui.add_space(8.0);
                            let enable_btn = text_button(
                                ui,
                                "Enable Sync",
                                ButtonImportance::High,
                                theme_name,
                            );
                            if is_top {
                                self.snapshot
                                    .modal_buttons
                                    .push(("Enable Sync".into(), enable_btn.rect));
                            }
                            if enable_btn.clicked() {
                                *out = Some(ModalResult::EnableSync {
                                    token: sync_token_draft.clone(),
                                    gist_id: sync_gist_draft.clone(),
                                });
                            }
                        }
                    });

                ui.add_space(14.0);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let close = text_button(ui, "Close", ButtonImportance::Medium, theme_name);
                    if is_top {
                        self.snapshot
                            .modal_buttons
                            .push(("Close".into(), close.rect));
                    }
                    if close.clicked() {
                        *out = Some(ModalResult::CloseTop { close_app: false });
                    }
                });
            }
            Modal::PairPhone {
                pairing_uri,
                gist_id,
                copied,
            } => {
                ui.set_min_width(300.0_f32.min(max_modal_width));
                if is_top {
                    self.snapshot.modal_title = Some("Pair Phone".into());
                }
                ui.label(
                    RichText::new("Pair Phone")
                        .size(FONT_SIZE_HEADING)
                        .strong()
                        .color(p.foreground),
                );
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new("Scan this QR code in Scrivi on Android to sync your todos.")
                            .color(p.muted),
                    )
                    .wrap(),
                );
                ui.add_space(10.0);

                let qr_side = 220.0_f32.min((max_modal_width - 24.0).max(120.0));
                let qr_rect = ui
                    .vertical_centered(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(vec2(qr_side, qr_side), Sense::hover());
                        if let Ok(code) = qrcode::QrCode::new(pairing_uri.as_bytes()) {
                            paint_qr_code(ui, rect, &code);
                        }
                        rect
                    })
                    .inner;
                if is_top {
                    self.snapshot.modal_qr_rect = Some(qr_rect);
                }

                ui.add_space(8.0);
                ui.label(
                    RichText::new(format!("Gist ID: {gist_id}"))
                        .size(FONT_SIZE_SMALL)
                        .color(p.muted),
                );
                ui.add_space(12.0);

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let close = text_button(ui, "Close", ButtonImportance::Medium, theme_name);
                    ui.add_space(6.0);
                    let copy_label = if *copied {
                        "Copied!"
                    } else {
                        "Copy pairing code"
                    };
                    let copy_btn =
                        text_button(ui, copy_label, ButtonImportance::High, theme_name);
                    if is_top {
                        self.snapshot
                            .modal_buttons
                            .push(("Close".into(), close.rect));
                        self.snapshot
                            .modal_buttons
                            .push((copy_label.into(), copy_btn.rect));
                    }
                    if close.clicked() {
                        *out = Some(ModalResult::CloseTop { close_app: false });
                    } else if copy_btn.clicked() {
                        ui.ctx().copy_text(pairing_uri.clone());
                        *copied = true;
                    }
                });
            }
            Modal::DownloadingUpdate => {
                ui.set_min_width(300.0_f32.min(max_modal_width));
                if is_top {
                    self.snapshot.modal_title = Some("Downloading update".into());
                }
                ui.label(
                    RichText::new("Downloading update")
                        .size(FONT_SIZE_HEADING)
                        .strong()
                        .color(p.foreground),
                );
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.add(egui::Spinner::new());
                    ui.label(RichText::new("Downloading and verifying installer...").color(p.foreground));
                });
            }
        }
    }

    fn apply_modal_result(&mut self, ctx: &egui::Context, res: ModalResult) {
        match res {
            ModalResult::CloseTop { close_app } => {
                self.modals.pop();
                if close_app {
                    self.should_close = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                }
            }
            ModalResult::ConfirmYes(kind) => {
                self.modals.pop();
                match kind {
                    ConfirmKind::DeleteCategory(id) => {
                        if let Some(db) = self.db.as_mut() {
                            if let Err(err) = db.delete_category(id) {
                                self.push_error(err.to_string());
                            }
                        }
                    }
                    ConfirmKind::DeleteTodoWithChildren(id) => {
                        if let Some(db) = self.db.as_mut() {
                            if let Err(err) = db.delete(id) {
                                self.push_error(err.to_string());
                            }
                        }
                    }
                    ConfirmKind::DisconnectSync => {
                        if let Some(db) = self.db.as_mut() {
                            if let Err(err) = db.set_sync_config(None, None) {
                                self.push_error(err.to_string());
                                return;
                            }
                        }
                        if let Some(ctrl) = &self.sync {
                            ctrl.send(SyncCommand::Disconnect);
                        }
                        self.pending_sync_push_at = None;
                        self.sync_status = SyncStatus::Disabled;
                    }
                    ConfirmKind::InstallUpdate { download_url, .. } => {
                        self.push_modal(Modal::DownloadingUpdate);
                        if let Some(ctrl) = &self.updates {
                            ctrl.start_install(ctx.clone(), download_url);
                        }
                    }
                }
            }
            ModalResult::ConfirmNo(kind) => {
                self.modals.pop();
                if let ConfirmKind::InstallUpdate { version, .. } = kind {
                    if let Some(ctrl) = &mut self.updates {
                        ctrl.declined_version = Some(version);
                    }
                }
            }
            ModalResult::PickEmoji { target, emoji } => {
                self.modals.pop();
                match target {
                    EmojiTarget::NewCategory => {
                        self.new_category_icon = emoji;
                    }
                    EmojiTarget::Category(category_id) => {
                        if let Some(db) = self.db.as_mut() {
                            if let Err(err) = db.set_category_icon(category_id, &emoji) {
                                self.push_error(err.to_string());
                            }
                        }
                    }
                }
            }
            ModalResult::PickColor { category_id, color } => {
                self.modals.pop();
                if let Some(db) = self.db.as_mut() {
                    if let Err(err) = db.set_category_color(category_id, &color) {
                        self.push_error(err.to_string());
                    }
                }
            }
            ModalResult::SaveTodoEdit { todo_id, title } => {
                if let Some(db) = self.db.as_mut() {
                    match db.set_title(todo_id, &title) {
                        Ok(()) => {
                            self.modals.pop();
                        }
                        Err(err) => {
                            self.push_error(err.to_string());
                        }
                    }
                }
            }
            ModalResult::SelectTheme(name) => {
                if let Some(db) = self.db.as_mut() {
                    match db.set_app_theme(&name) {
                        Ok(()) => {
                            apply_egui_theme(ctx, &name);
                            self.theme_applied = name;
                        }
                        Err(err) => {
                            self.push_error(err.to_string());
                        }
                    }
                }
            }
            ModalResult::ToggleStartup(next) => match self.platform.set_startup(next) {
                Ok(()) => {
                    for (_, m) in self.modals.iter_mut().rev() {
                        if let Modal::Settings {
                            startup_checked, ..
                        } = m
                        {
                            *startup_checked = next;
                            break;
                        }
                    }
                }
                Err(err) => {
                    self.push_error(err);
                }
            },
            ModalResult::EnableSync { token, gist_id } => {
                let Some(db) = self.db.as_ref() else {
                    return;
                };
                let snapshot = db.export_sync_snapshot();
                if self.sync.is_none() {
                    let ctrl = SyncController::start(
                        ctx.clone(),
                        None,
                        None,
                        snapshot.clone(),
                        self.sync_api_base.clone(),
                    );
                    self.sync = Some(ctrl);
                }
                if let Some(ctrl) = &self.sync {
                    ctrl.send(SyncCommand::Configure {
                        token,
                        gist_id: if gist_id.trim().is_empty() {
                            None
                        } else {
                            Some(gist_id)
                        },
                        snapshot,
                    });
                }
            }
            ModalResult::SyncNow => {
                if let Some(db) = self.db.as_ref() {
                    if db.sync_config().is_some() {
                        let snapshot = db.export_sync_snapshot();
                        if self.sync.is_none() {
                            let ctrl = SyncController::start(
                                ctx.clone(),
                                db.sync_config(),
                                db.sync_etag().map(str::to_string),
                                snapshot,
                                self.sync_api_base.clone(),
                            );
                            self.sync = Some(ctrl);
                        } else if let Some(ctrl) = &self.sync {
                            ctrl.send(SyncCommand::SyncNow {
                                snapshot,
                                force_push: false,
                            });
                        }
                    }
                }
            }
            ModalResult::OpenPairPhone => {
                if let Some(cfg) = self.db.as_ref().and_then(MemoryDb::sync_config) {
                    let pairing_uri = format_pairing_uri(&cfg.token, &cfg.gist_id);
                    self.push_modal(Modal::PairPhone {
                        pairing_uri,
                        gist_id: cfg.gist_id,
                        copied: false,
                    });
                }
            }
            ModalResult::ConfirmDisconnectSync => {
                self.push_modal(Modal::Confirm {
                    title: "Disconnect sync?".into(),
                    message: "Stop syncing with GitHub Gist? Your local todos will be kept.".into(),
                    kind: ConfirmKind::DisconnectSync,
                });
            }
        }
    }
}

impl eframe::App for ScriviApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.render(ctx);
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        if let Some(ctrl) = &self.updates {
            ctrl.cancel();
        }
        if let Some(ctrl) = &self.sync {
            ctrl.cancel();
        }
        if let Some(db) = self.db.as_mut() {
            if let Err(err) = db.close() {
                eprintln!("close todo database: {err}");
            }
        }
    }
}

enum UiAction {
    AddTodo { category_id: i64 },
    SetTodoDone { id: i64, done: bool },
    SetTodoPriority { id: i64, high_priority: bool },
    DeleteTodo { id: i64 },
    ConfirmDeleteTodoWithChildren { id: i64, name: String, child_count: usize },
    OpenEditTodo { todo: Todo },
    OpenCategoryEmojiPicker { category_id: i64, selected: String },
    OpenColorPicker { category_id: i64, selected: String },
    ConfirmDeleteCategory { id: i64, name: String },
    SetCategoryWidth { id: i64, width: Option<i64> },
    SetCategoryHeight { id: i64, height: Option<i64> },
    SetCategorySize { id: i64, width: Option<i64>, height: Option<i64> },
}

enum ModalResult {
    CloseTop { close_app: bool },
    ConfirmYes(ConfirmKind),
    ConfirmNo(ConfirmKind),
    PickEmoji { target: EmojiTarget, emoji: String },
    PickColor { category_id: i64, color: String },
    SaveTodoEdit { todo_id: i64, title: String },
    SelectTheme(String),
    ToggleStartup(bool),
    EnableSync { token: String, gist_id: String },
    SyncNow,
    OpenPairPhone,
    ConfirmDisconnectSync,
}

pub fn render_multiline_submit_entry(
    ui: &mut Ui,
    id: Id,
    text: &mut String,
    hint: &str,
    width: f32,
    desired_rows: usize,
    focus_now: bool,
) -> (Response, bool) {
    let shift_enter = KeyboardShortcut::new(Modifiers::SHIFT, Key::Enter);
    let margin = MULTILINE_TEXTBOX_MARGIN;
    let output = TextEdit::multiline(text)
        .id(id)
        .font(FontId::proportional(FONT_SIZE_BODY))
        .hint_text(hint)
        .margin(margin)
        .desired_width((width - margin.sum().x).max(0.0))
        .desired_rows(desired_rows)
        .return_key(shift_enter)
        .show(ui);

    if focus_now {
        output.response.request_focus();
    }

    let enter_submit = output.response.has_focus()
        && ui.input_mut(|i| {
            let mut found = false;
            i.events.retain(|ev| {
                if let egui::Event::Key {
                    key: Key::Enter,
                    pressed: true,
                    modifiers,
                    ..
                } = ev
                {
                    if !modifiers.shift
                        && !modifiers.alt
                        && !modifiers.ctrl
                        && !modifiers.command
                    {
                        found = true;
                        return false;
                    }
                }
                true
            });
            found
        });

    (output.response, enter_submit)
}

pub fn layout_todo_galley(
    ui: &Ui,
    title: &str,
    wrap_width: f32,
    font_id: FontId,
    color: Color32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = LayoutJob::single_section(
        title.to_string(),
        TextFormat {
            font_id,
            color,
            ..Default::default()
        },
    );
    job.wrap = TextWrapping {
        max_width: wrap_width.max(1.0),
        break_anywhere: false,
        overflow_character: None,
        ..Default::default()
    };
    ui.fonts(|f| f.layout_job(job))
}

#[allow(clippy::too_many_arguments)]
pub fn paint_todo_title(
    ui: &Ui,
    title_rect: Rect,
    inner_pad_x: f32,
    inner_pad_y: f32,
    galley: std::sync::Arc<egui::Galley>,
    required_height: f32,
    done: bool,
    ink: Color32,
) -> TodoTitleMetrics {
    let start_y = title_rect.top()
        + ((title_rect.height() - galley.size().y) * 0.5).max(inner_pad_y);
    let text_pos = pos2(title_rect.left() + inner_pad_x, start_y);

    let mut lines = Vec::with_capacity(galley.rows.len());
    for row in &galley.rows {
        let line_text: String = row.glyphs.iter().map(|g| g.chr).collect();
        let non_ws: Vec<_> = row
            .glyphs
            .iter()
            .filter(|g| !g.chr.is_whitespace())
            .collect();
        let row_rect_abs = row.rect.translate(text_pos.to_vec2());
        let strike_segment = if done && !non_ws.is_empty() {
            let x_min = text_pos.x + non_ws.first().map(|g| g.pos.x).unwrap_or(row.rect.min.x);
            let x_max = text_pos.x + non_ws.last().map(|g| g.max_x()).unwrap_or(row.rect.max.x);
            let y = text_pos.y + row.rect.center().y;
            Some((pos2(x_min, y), pos2(x_max, y)))
        } else {
            None
        };
        lines.push(RenderedTitleLine {
            text: line_text,
            text_rect: row_rect_abs,
            strike_segment,
        });
    }

    let painter = ui.painter().with_clip_rect(ui.clip_rect().intersect(title_rect));
    painter.galley(text_pos, galley, ink);

    if done {
        for line in &lines {
            if let Some((a, b)) = line.strike_segment {
                painter.line_segment([a, b], Stroke::new(1.2_f32, ink));
            }
        }
    }

    TodoTitleMetrics {
        rect: title_rect,
        required_height,
        lines,
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_todo_drop_indicator(
    ui: &Ui,
    scroll_inner_rect: Rect,
    scroll_avail: Rect,
    rows: &[TodoDropRow],
    dragged_id: i64,
    target: TodoDropTarget,
    color: Color32,
) {
    let visible: Vec<&TodoDropRow> = rows
        .iter()
        .filter(|r| r.id != dragged_id && r.parent_id != Some(dragged_id))
        .collect();
    let painter = ui
        .painter()
        .with_clip_rect(ui.clip_rect().intersect(scroll_inner_rect));

    let (x_left, y) = if let Some(pid) = target.parent_id {
        let parent_row = visible.iter().copied().find(|r| r.id == pid);
        if let Some(p_row) = parent_row {
            painter.rect_stroke(
                p_row.rect,
                CornerRadius::same(6),
                Stroke::new(1.5_f32, color),
                egui::StrokeKind::Inside,
            );
        }
        let siblings: Vec<&TodoDropRow> = visible
            .iter()
            .copied()
            .filter(|r| r.parent_id == Some(pid))
            .collect();
        let line_y = if siblings.is_empty() {
            parent_row
                .map(|r| r.rect.bottom() + 2.0)
                .unwrap_or_else(|| scroll_avail.top() + 2.0)
        } else if target.index == 0 {
            siblings[0].rect.top() - 2.0
        } else if target.index < siblings.len() {
            0.5 * (siblings[target.index - 1].rect.bottom() + siblings[target.index].rect.top())
        } else {
            siblings.last().unwrap().rect.bottom() + 2.0
        };
        (scroll_avail.left() + SUBTODO_INDENT, line_y)
    } else {
        let top_rows: Vec<&TodoDropRow> = visible
            .iter()
            .copied()
            .filter(|r| r.parent_id.is_none())
            .collect();
        let line_y = if top_rows.is_empty() {
            scroll_avail.top() + 2.0
        } else if target.index == 0 {
            top_rows[0].rect.top() - 2.0
        } else if target.index < top_rows.len() {
            let next_top = top_rows[target.index];
            let next_pos = visible.iter().position(|r| r.id == next_top.id).unwrap();
            let prev_bottom = visible[next_pos - 1].rect.bottom();
            0.5 * (prev_bottom + next_top.rect.top())
        } else {
            visible.last().unwrap().rect.bottom() + 2.0
        };
        (scroll_avail.left(), line_y)
    };

    let x_right = scroll_avail.right();
    if x_right > x_left + 3.0 {
        painter.circle_filled(pos2(x_left + 3.0, y), 3.0, color);
        painter.line_segment(
            [pos2(x_left + 3.0, y), pos2(x_right, y)],
            Stroke::new(2.0_f32, color),
        );
    }
}

fn paint_resize_grip(ui: &Ui, clip_rect: Rect, handle_rect: Rect, color: Color32) {
    let grip_width = (handle_rect.width() * 0.16)
        .clamp(28.0, 44.0)
        .min(handle_rect.width());
    let grip_rect = Rect::from_center_size(handle_rect.center(), vec2(grip_width, 3.0));
    ui.painter()
        .with_clip_rect(clip_rect)
        .rect_filled(grip_rect, CornerRadius::same(2), color);
}

fn paint_vertical_resize_grip(ui: &Ui, clip_rect: Rect, handle_rect: Rect, color: Color32) {
    let grip_height = (handle_rect.height() * 0.16)
        .clamp(28.0, 44.0)
        .min(handle_rect.height());
    let grip_rect = Rect::from_center_size(handle_rect.center(), vec2(3.0, grip_height));
    ui.painter()
        .with_clip_rect(clip_rect)
        .rect_filled(grip_rect, CornerRadius::same(2), color);
}

fn paint_corner_resize_grip(ui: &Ui, clip_rect: Rect, handle_rect: Rect, color: Color32) {
    let painter = ui.painter().with_clip_rect(clip_rect);
    let r = handle_rect.right();
    let b = handle_rect.bottom();
    let stroke = Stroke::new(1.5_f32, color);
    painter.line_segment([pos2(r - 11.0, b - 3.0), pos2(r - 3.0, b - 11.0)], stroke);
    painter.line_segment([pos2(r - 7.0, b - 3.0), pos2(r - 3.0, b - 7.0)], stroke);
}

fn paint_qr_code(ui: &Ui, rect: Rect, code: &qrcode::QrCode) {
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), Color32::WHITE);
    let width = code.width();
    let quiet = 4usize;
    let total = width + quiet * 2;
    let cell = rect.width() / (total as f32);
    for y in 0..width {
        for x in 0..width {
            if code[(x, y)] == qrcode::Color::Dark {
                let x0 = rect.left() + (x + quiet) as f32 * cell;
                let y0 = rect.top() + (y + quiet) as f32 * cell;
                let x1 = rect.left() + (x + quiet + 1) as f32 * cell;
                let y1 = rect.top() + (y + quiet + 1) as f32 * cell;
                painter.rect_filled(
                    Rect::from_min_max(pos2(x0, y0), pos2(x1, y1)),
                    CornerRadius::ZERO,
                    Color32::BLACK,
                );
            }
        }
    }
}

fn button_colors(
    importance: ButtonImportance,
    hovered: bool,
    disabled: bool,
    theme_name: &str,
) -> (Color32, Color32, Stroke) {
    let p = palette(theme_name);
    if disabled {
        return (p.button, p.muted, Stroke::new(1.0_f32, p.border));
    }
    match importance {
        ButtonImportance::High => {
            let bg = if hovered {
                Color32::from_rgb(
                    p.primary.r().saturating_add(12),
                    p.primary.g().saturating_add(12),
                    p.primary.b().saturating_add(12),
                )
            } else {
                p.primary
            };
            (bg, p.on_primary, Stroke::NONE)
        }
        ButtonImportance::Medium => {
            let bg = if hovered { p.surface } else { p.button };
            let stroke = if hovered {
                Stroke::new(1.0_f32, p.primary)
            } else {
                Stroke::new(1.0_f32, p.border)
            };
            (bg, p.foreground, stroke)
        }
        ButtonImportance::Low => {
            let bg = if hovered {
                Color32::from_rgba_unmultiplied(p.primary.r(), p.primary.g(), p.primary.b(), 36)
            } else {
                Color32::TRANSPARENT
            };
            let fg = if hovered { p.foreground } else { p.muted };
            (bg, fg, Stroke::NONE)
        }
    }
}

pub fn pointer_button(
    ui: &mut Ui,
    text: &str,
    enabled: bool,
    theme_name: &str,
) -> Response {
    ui.add_enabled_ui(enabled, |ui| {
        text_button_impl(ui, text, None, ButtonImportance::Medium, enabled, theme_name)
    })
    .inner
}

fn text_button(
    ui: &mut Ui,
    text: &str,
    importance: ButtonImportance,
    theme_name: &str,
) -> Response {
    text_button_impl(ui, text, None, importance, true, theme_name)
}

fn text_button_sized(
    ui: &mut Ui,
    text: &str,
    size: Vec2,
    importance: ButtonImportance,
    theme_name: &str,
) -> Response {
    text_button_impl(ui, text, Some(size), importance, true, theme_name)
}

fn text_button_impl(
    ui: &mut Ui,
    text: &str,
    explicit_size: Option<Vec2>,
    importance: ButtonImportance,
    enabled: bool,
    theme_name: &str,
) -> Response {
    let font_id = FontId::proportional(FONT_SIZE_BUTTON);
    let galley = ui.fonts(|f| f.layout_no_wrap(text.to_string(), font_id, Color32::WHITE));
    let desired = explicit_size.unwrap_or_else(|| {
        vec2((galley.size().x + 24.0).max(64.0), (galley.size().y + 14.0).max(32.0))
    });
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(desired, sense);
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    let (bg, fg, stroke) = button_colors(importance, resp.hovered(), !enabled, theme_name);
    ui.painter()
        .rect(rect, CornerRadius::same(6), bg, stroke, egui::StrokeKind::Middle);
    let colored_galley = ui.fonts(|f| {
        f.layout_no_wrap(text.to_string(), FontId::proportional(FONT_SIZE_BUTTON), fg)
    });
    let text_pos = rect.center() - colored_galley.size() * 0.5;
    ui.painter().galley(text_pos, colored_galley, fg);
    resp
}

fn icon_text_button(
    ui: &mut Ui,
    text: &str,
    importance: ButtonImportance,
    theme_name: &str,
    paint_icon: impl FnOnce(&Ui, Rect, Color32),
) -> Response {
    icon_text_button_impl(ui, text, None, importance, theme_name, paint_icon)
}

fn icon_text_button_sized(
    ui: &mut Ui,
    text: &str,
    size: Vec2,
    importance: ButtonImportance,
    theme_name: &str,
    paint_icon: impl FnOnce(&Ui, Rect, Color32),
) -> Response {
    icon_text_button_impl(ui, text, Some(size), importance, theme_name, paint_icon)
}

fn icon_text_button_width(ui: &Ui, text: &str) -> f32 {
    let font_id = FontId::proportional(FONT_SIZE_BUTTON);
    let galley = ui.fonts(|f| f.layout_no_wrap(text.to_string(), font_id, Color32::WHITE));
    icon_text_button_width_for_galley(&galley)
}

fn icon_text_button_width_for_galley(galley: &egui::Galley) -> f32 {
    let icon_side = 16.0;
    let gap = 6.0;
    (icon_side + gap + galley.size().x + 22.0).max(74.0)
}

fn icon_text_button_impl(
    ui: &mut Ui,
    text: &str,
    explicit_size: Option<Vec2>,
    importance: ButtonImportance,
    theme_name: &str,
    paint_icon: impl FnOnce(&Ui, Rect, Color32),
) -> Response {
    let font_id = FontId::proportional(FONT_SIZE_BUTTON);
    let galley = ui.fonts(|f| f.layout_no_wrap(text.to_string(), font_id, Color32::WHITE));
    let icon_side = 16.0;
    let gap = 6.0;
    let desired = explicit_size.unwrap_or_else(|| {
        vec2(
            icon_text_button_width_for_galley(&galley),
            (galley.size().y + 14.0).max(32.0),
        )
    });
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    let (bg, fg, stroke) = button_colors(importance, resp.hovered(), false, theme_name);
    ui.painter()
        .rect(rect, CornerRadius::same(6), bg, stroke, egui::StrokeKind::Middle);

    let total_w = icon_side + gap + galley.size().x;
    let start_x = rect.center().x - total_w * 0.5;
    let icon_rect = Rect::from_min_size(
        pos2(start_x, rect.center().y - icon_side * 0.5),
        vec2(icon_side, icon_side),
    );
    paint_icon(ui, icon_rect, fg);

    let colored_galley = ui.fonts(|f| {
        f.layout_no_wrap(text.to_string(), FontId::proportional(FONT_SIZE_BUTTON), fg)
    });
    let text_pos = pos2(
        icon_rect.right() + gap,
        rect.center().y - colored_galley.size().y * 0.5,
    );
    ui.painter().galley(text_pos, colored_galley, fg);
    resp
}

fn icon_button_in_rect(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    importance: ButtonImportance,
    theme_name: &str,
    paint_icon: impl FnOnce(&Ui, Rect, Color32),
) -> Response {
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    let (bg, fg, stroke) = button_colors(importance, resp.hovered(), false, theme_name);
    ui.painter()
        .rect(rect, CornerRadius::same(6), bg, stroke, egui::StrokeKind::Middle);
    let icon_side = rect.width().min(rect.height()) * 0.68;
    let icon_rect = Rect::from_center_size(rect.center(), vec2(icon_side, icon_side));
    paint_icon(ui, icon_rect, fg);
    resp
}

fn emoji_button(
    ui: &mut Ui,
    emoji: &str,
    selected: bool,
    size: Vec2,
    theme_name: &str,
) -> Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    paint_emoji_button_visuals(ui, rect, resp.hovered(), emoji, selected, theme_name);
    resp
}

fn emoji_button_in_rect(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    emoji: &str,
    selected: bool,
    theme_name: &str,
) -> Response {
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(CursorIcon::PointingHand);
    paint_emoji_button_visuals(ui, rect, resp.hovered(), emoji, selected, theme_name);
    resp
}

fn paint_emoji_button_visuals(
    ui: &Ui,
    rect: Rect,
    hovered: bool,
    emoji: &str,
    selected: bool,
    theme_name: &str,
) {
    let p = palette(theme_name);
    let importance = if selected {
        ButtonImportance::High
    } else {
        ButtonImportance::Medium
    };
    let (bg, fg, stroke) = button_colors(importance, hovered, false, theme_name);
    ui.painter()
        .rect(rect, CornerRadius::same(6), bg, stroke, egui::StrokeKind::Middle);
    let ink = if selected { p.on_primary } else { fg };
    icons::paint_emoji_or_plus(ui, rect, emoji, ink, 0.70);
}

pub fn todo_checkbox(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    checked: bool,
    theme_name: &str,
) -> Response {
    todo_checkbox_enabled(ui, rect, id, checked, true, theme_name)
}

pub fn todo_checkbox_enabled(
    ui: &mut Ui,
    rect: Rect,
    id: Id,
    checked: bool,
    enabled: bool,
    theme_name: &str,
) -> Response {
    let p = palette(theme_name);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let resp = ui.interact(rect, id, sense);
    let resp = if enabled {
        resp.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        resp
    };
    let (bg, stroke) = if checked {
        (p.primary, Stroke::NONE)
    } else {
        let border_color = if resp.hovered() && enabled {
            p.primary
        } else {
            p.border
        };
        (p.input, Stroke::new(1.5_f32, border_color))
    };
    ui.painter()
        .rect(rect, CornerRadius::same(4), bg, stroke, egui::StrokeKind::Middle);
    if checked {
        icons::paint_check(ui, rect, p.on_primary);
    }
    resp
}
