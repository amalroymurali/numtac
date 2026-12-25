//! NumTacStudio — a local desktop studio for Quarto-based computational studies.
//!
//! Instruction Set §5 module map:
//!   fs_guard       — closed chapter schema, stage-file reads (implemented)
//!   chapter_index  — study discovery and validation (implemented)
//!   preview_server — loopback HTTP server for plots/ and dashboard.html (implemented)
//!   decision_log   — append-only decision log (implemented)
//!   provenance     — figure → plot → data validation (implemented)
//!   ssh_bridge     — job submission stub (implemented)
//!   agent_runner   — gated command subprocesses (implemented)
//!   agent_bridge   — gated LLM agent runs with tool-call logging (implemented)
//!   watcher        — debounced filesystem events (phase 1, pending)

pub mod agent_bridge;
pub mod agent_live;
pub mod agent_runner;
pub mod billboard;
pub mod chapter_index;
pub mod decision_log;
pub mod error;
pub mod fs_guard;
pub mod insert_live;
pub mod mandates;
pub mod opencode_web;
pub mod param_index;
pub mod present;
pub mod present_live;
pub mod preview_server;
pub mod provenance;
pub mod signing;
pub mod ssh_bridge;
pub mod web_edit_audit;

mod commands;

use tauri::menu::{AboutMetadata, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{Emitter, Manager};

use agent_live::AgentLiveState;
use opencode_web::OpenCodeWebState;
use present_live::PresentLiveState;
use preview_server::PreviewServer;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .manage(PreviewServer::default())
        .manage(OpenCodeWebState::default())
        .manage(PresentLiveState::default())
        .manage(AgentLiveState::default())
        .manage(insert_live::InsertState::default())
        .setup(|app| {
            // The default desktop menu has no Settings item and none of the
            // studio's commands. Every item emits its id as a `menu` event;
            // App.svelte runs the same function as the matching key handler.
            let settings = MenuItemBuilder::with_id("settings", "Settings…")
                .accelerator("CmdOrCtrl+,")
                .build(app)?;
            let app_menu_builder = SubmenuBuilder::new(app, "NumTacStudio")
                .about(Some(AboutMetadata::default()))
                .separator()
                .item(&settings);
            #[cfg(target_os = "macos")]
            let app_menu_builder = app_menu_builder
                .separator()
                .services()
                .separator()
                .hide()
                .hide_others()
                .show_all();
            let app_menu = app_menu_builder.separator().quit().build()?;

            let new_chapter = MenuItemBuilder::with_id("new-chapter", "New Chapter…")
                .accelerator("CmdOrCtrl+N")
                .build(app)?;
            let open = MenuItemBuilder::with_id("open", "Open Study…")
                .accelerator("CmdOrCtrl+O")
                .build(app)?;
            let save = MenuItemBuilder::with_id("save", "Save")
                .accelerator("CmdOrCtrl+S")
                .build(app)?;
            let rescan = MenuItemBuilder::with_id("rescan", "Rescan Study")
                .accelerator("CmdOrCtrl+R")
                .build(app)?;
            let file_menu = SubmenuBuilder::new(app, "File")
                .item(&new_chapter)
                .item(&open)
                .item(&save)
                .item(&rescan)
                .separator()
                .close_window()
                .build()?;

            let edit_menu = SubmenuBuilder::new(app, "Edit")
                .undo()
                .redo()
                .separator()
                .cut()
                .copy()
                .paste()
                .select_all()
                .build()?;

            let hide_sidebar = MenuItemBuilder::with_id("hide-sidebar", "Hide Chapter List")
                .accelerator("CmdOrCtrl+\\")
                .build(app)?;
            let larger = MenuItemBuilder::with_id("font-larger", "Larger Text")
                .accelerator("CmdOrCtrl+=")
                .build(app)?;
            let smaller = MenuItemBuilder::with_id("font-smaller", "Smaller Text")
                .accelerator("CmdOrCtrl+-")
                .build(app)?;
            let reset_text = MenuItemBuilder::with_id("font-reset", "Reset Text")
                .accelerator("CmdOrCtrl+0")
                .build(app)?;
            let shortcuts = MenuItemBuilder::with_id("shortcuts", "Keyboard Shortcuts")
                .accelerator("CmdOrCtrl+/")
                .build(app)?;
            let view_menu = SubmenuBuilder::new(app, "View")
                .item(&hide_sidebar)
                .separator()
                .item(&larger)
                .item(&smaller)
                .item(&reset_text)
                .separator()
                .item(&shortcuts)
                .separator()
                .fullscreen()
                .build()?;

            let window_menu = SubmenuBuilder::new(app, "Window")
                .minimize()
                .maximize()
                .separator()
                .close_window()
                .build()?;

            let menu = MenuBuilder::new(app)
                .items(&[
                    &app_menu,
                    &file_menu,
                    &edit_menu,
                    &view_menu,
                    &window_menu,
                ])
                .build()?;
            app.set_menu(menu)?;
            Ok(())
        })
        .on_menu_event(|app, event| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.emit("menu", event.id().0.clone());
            }
        })
        .on_window_event(|window, event| {
            if window.label() == "main" && matches!(event, tauri::WindowEvent::Destroyed) {
                if let Some(preview) = window.app_handle().get_webview_window("present-preview") {
                    let _ = preview.close();
                }
            }
        })
        .invoke_handler(tauri::generate_handler![
            commands::open_study,
            commands::create_chapter,
            commands::save_stage_file,
            commands::read_stage_file,
            commands::billboard_read,
            commands::billboard_add_card,
            commands::billboard_update_card,
            commands::billboard_remove_card,
            commands::billboard_restore_card,
            commands::billboard_move_card,
            commands::billboard_move_section,
            commands::billboard_check_sign,
            commands::billboard_propose_sign,
            commands::billboard_propose_retire,
            commands::billboard_generate_card,
            commands::billboard_mandates,
            commands::audit_web_edit,
            commands::present_export_pdf,
            commands::start_preview_server,
            commands::stop_preview_server,
            commands::list_plots,
            commands::reveal_plot,
            commands::plot_dimensions,
            commands::resolve_plot_artifact,
            commands::check_provenance,
            commands::list_decisions,
            commands::list_decision_blocks,
            commands::list_executions,
            commands::decide,
            commands::run_decision,
            commands::run_agent,
            commands::start_agent_queue,
            commands::agent_run_view,
            commands::cancel_agent_run,
            commands::agent_chat,
            commands::dispatch_agent,
            commands::agent_insert,
            commands::insert_start,
            commands::insert_run,
            commands::insert_cancel,
            commands::build_present,
            commands::load_present,
            commands::load_present_source,
            commands::save_present_source,
            commands::render_present_full,
            commands::render_present_slide,
            commands::set_present_slide_render,
            commands::present_run,
            commands::cancel_present_run,
            commands::present_chat,
            commands::add_entry,
            commands::propose_entry,
            commands::delete_entry,
            commands::edit_decision,
            commands::draft_entry,
            commands::chat_send,
            commands::chat_history,
            commands::opencode_chat_url,
            commands::opencode_last_reply,
            commands::complete_decision,
            commands::submit_job,
            commands::parameter_index,
            commands::parameter_index_status,
            commands::index_parameters,
            commands::job_status,
            commands::job_set_host,
            commands::initial_study,
            commands::set_menu_shortcuts,
            commands::app_info
        ])
        .run(tauri::generate_context!())
        .expect("error while running NumTacStudio");
}
