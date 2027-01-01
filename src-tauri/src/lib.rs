pub mod commands;
pub mod db;
pub mod error;
pub mod modules;
pub mod state;

use db::Database;
use modules::activity_logger::ActivityLogger;
use state::AppState;

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let database =
        Database::open_default().expect("Failed to initialize local AURA SQLite database");

    let _ = ActivityLogger::record(
        &database,
        "Agent Core",
        "app.started",
        "info",
        "success",
        "AURA Milestone 1 backend initialized with local SQLite storage.",
    );

    tauri::Builder::default()
        .manage(AppState::new(database))
        .invoke_handler(tauri::generate_handler![
            commands::agent::run_agent,
            commands::chat::create_conversation,
            commands::chat::list_conversations,
            commands::chat::get_conversation,
            commands::chat::get_conversation_history,
            commands::chat::send_chat_message,
            commands::chat::cancel_chat_message,
            commands::agent::cancel_agent_run,
            commands::agent::get_agent_mode,
            commands::agent::list_pending_approvals,
            commands::agent::approve_tool_request,
            commands::agent::reject_tool_request,
            commands::agent::execute_approved_tool,
            commands::agent::list_recoverable_agent_runs,
            commands::agent::get_stored_agent_run,
            commands::agent::resume_agent_run,
            commands::get_dashboard_snapshot,
            commands::get_system_resources,
            commands::check_ollama_status,
            commands::get_settings,
            commands::update_settings,
            commands::set_emergency_stop,
            commands::list_activity,
            commands::list_memories,
            commands::create_memory,
            commands::update_memory,
            commands::delete_memory,
            commands::list_tasks,
            commands::create_task,
            commands::update_task_status,
            commands::delete_task,
            commands::list_tools,
            commands::update_tool_permission,
            commands::list_authorized_paths,
            commands::add_authorized_path,
            commands::remove_authorized_path,
            commands::search_authorized_filenames,
            commands::search_authorized_content,
            commands::refresh_authorized_file_index,
            commands::extract_authorized_document,
            commands::preview_file_operation,
            commands::execute_approved_file_operation,
        ])
        .run(tauri::generate_context!())
        .expect("error while running AURA Tauri application");
}
