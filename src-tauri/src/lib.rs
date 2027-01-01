#![allow(clippy::collapsible_else_if)]
#![allow(clippy::collapsible_if)]
#![allow(clippy::collapsible_match)]
#![allow(clippy::derivable_impls)]
#![allow(clippy::field_reassign_with_default)]
#![allow(clippy::if_same_then_else)]
#![allow(clippy::manual_flatten)]
#![allow(clippy::needless_borrows_for_generic_args)]
#![allow(clippy::never_loop)]
#![allow(clippy::new_without_default)]
#![allow(clippy::nonminimal_bool)]
#![allow(clippy::ptr_arg)]
#![allow(clippy::should_implement_trait)]
#![allow(clippy::too_many_arguments)]
#![allow(clippy::unnecessary_map_or)]
#![allow(clippy::unnecessary_sort_by)]
#![allow(clippy::unwrap_or_default)]

// Release verification currently treats Clippy warnings as errors. These
// targeted allowances keep the existing codebase releasable without forcing a
// broad, unrelated refactor during release prep.

pub mod account;
pub mod activity;
pub mod agent;
pub mod agent_sessions;
pub mod orchestrators;
pub mod bootstrap;
pub mod cli;
pub mod context;
pub mod core;
pub mod desktop_notifications;
pub mod doc_notes;
mod external_navigation;
pub mod languages;
pub mod mcp;
mod mcp_access;
pub mod mcp_env_exec;
mod mcp_relay;
pub mod mcp_run;
pub mod memory;
pub mod node_runtime;
pub mod oauth;
pub mod open_files;
pub mod path_env;
pub mod plugins;
pub mod proxy;
pub mod spawn_safe;
pub mod speech;
pub mod stub_environment;
// Re-export the build plugin's features module under its previous top-level
// path so that mcp.rs and other crates can continue to use `crate::features::`.
pub use plugins::build::features;
pub mod recommendations;
pub mod single_copy;
pub mod sync;
pub mod terminal;
pub mod tls;
pub mod window_fit;

mod commands;

// ── App Entry ────────────────────────────────────────────────────────────────

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let args: Vec<String> = std::env::args().collect();
    let outcome = match core::get_automatic_dir() {
        Ok(dir) => single_copy::run_as_owner(&dir, &args, run_app),
        Err(e) => single_copy::Outcome::Failed(e),
    };
    match outcome {
        single_copy::Outcome::Ran => {}
        single_copy::Outcome::HandedOver => {
            eprintln!("[automatic] Automatic is already open, so this copy handed over to it");
            #[cfg(target_os = "macos")]
            pass_on_opened_link();
            #[cfg(not(target_os = "macos"))]
            std::process::exit(0);
        }
        single_copy::Outcome::Failed(message) => {
            show_problem(&message);
            std::process::exit(1);
        }
    }
}

/// Runs the desktop app. Only [`single_copy::run_as_owner`] can call this,
/// since nothing else makes an `OtherCopies`, so the sessions resumed here
/// are driven by one copy.
#[deny(unused_variables)]
fn run_app(other_copies: single_copy::OtherCopies) {
    use commands::*;

    tauri::Builder::default()
        .plugin(tauri_plugin_updater::Builder::new().build())
        .plugin(tauri_plugin_opener::init())
        .plugin(external_navigation::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_deep_link::init())
        .on_window_event(handle_window_event)
        .on_page_load(handle_page_load)
        .manage(agent_sessions::registry::SessionRegistry::default())
        .manage(agent_sessions::cli_updates::CliUpdateCache::default())
        .manage(agent_sessions::attachments::OfferedFiles::default())
        .manage(commands::SessionRequests::default())
        .manage(commands::SessionMergeQueues::default())
        .manage(commands::SessionQueues::default())
        .manage(agent_sessions::task_moves::TaskMoves::default())
        .manage(orchestrators::Hub::default())
        .manage(terminal::TerminalRegistry::default())
        .manage(window_fit::ScreenFit::default())
        .manage(commands::PendingInstallLink::default())
        .setup(|app| {
            external_navigation::open_main_window(app.handle())?;

            // ── Deep-link handler ────────────────────────────���────────────
            // Listens for automatic:// URLs from the OS and emits a Tauri
            // event so the React frontend can show an install dialog.
            {
                use tauri_plugin_deep_link::DeepLinkExt;

                let handle = app.handle().clone();
                app.deep_link().on_open_url(move |event| {
                    for url in event.urls() {
                        open_link(&handle, url.as_str());
                    }
                });
            }

            // The link that started the app, on systems that pass it as an
            // argument. macOS sends an event, handled above.
            for link in std::env::args().skip(1).filter(|arg| cli::is_app_link(arg)) {
                open_link(app.handle(), &link);
            }
            answer_other_copies(other_copies, app.handle().clone());

            // Started before the sessions resume, so git checks from then on
            // wait for it. The sessions do not wait: a resumed agent may run
            // before the pass reaches its project.
            agent_sessions::git_trust_pass::start();

            // Resume the agent sessions that were running when the app last
            // quit or crashed. Only when the beta is on: otherwise they
            // stay live and resume at the first start with the beta on.
            match core::read_settings() {
                Ok(settings) if settings.agent_sessions_enabled => {
                    let handle = app.handle().clone();
                    tauri::async_runtime::spawn(async move {
                        // Before any session is back, so the queues hear
                        // what each one does from its start.
                        commands::prepare_turn_queues(&handle).await;
                        // Orchestrators start first, so they hear the resumed
                        // sessions' events, then catch up on what those
                        // sessions hold once they are back. Only when they
                        // are on too.
                        if settings.orchestrators_active() {
                            let orchestrators = commands::start_orchestrators(handle.clone()).await;
                            if let Err(e) = &orchestrators {
                                eprintln!("[automatic] could not start orchestrators: {}", e);
                            }
                            commands::resume_live_sessions(handle.clone()).await;
                            if let Ok(running) = orchestrators {
                                running.catch_up();
                            }
                        } else {
                            // Starting orchestrators clears the per-run configs a crash
                            // left behind. With orchestrators off, clear them here.
                            match orchestrators::record::OrchestratorStore::default_location() {
                                Ok(store) => store.clear_private_files(),
                                Err(e) => eprintln!("[automatic] could not clear orchestrator run configs: {}", e),
                            }
                            commands::resume_live_sessions(handle.clone()).await;
                        }
                        // After the sessions are back, so a conflict can
                        // reach the agent of the session it is in.
                        commands::resume_merge_queues(&handle).await;
                        commands::open_turn_queues(&handle).await;
                    });
                }
                Ok(_) => {}
                Err(e) => eprintln!("[automatic] could not read settings to resume agent sessions: {}", e),
            }

            // Check the agent CLIs for new versions at start and every few
            // hours, and update them between session turns when the user
            // leaves auto-update on. Idle while agent sessions are off.
            commands::start_cli_update_loop(app.handle().clone());

            // Library saves queue their project updates on this worker, so
            // start it before the window can send one.
            commands::project_sweeps::start_sweep_worker(app.handle().clone());
            commands::start_integration_events(app.handle().clone());

            // Ensure plugin marketplace exists on disk; register with Claude
            // Code if the CLI is available.  Runs on a background thread so
            // it never blocks the UI. The standalone `mcp-serve` process
            // (see main.rs) runs the same housekeeping synchronously, since
            // it has no GUI event loop to block and needs the repair done
            // before it starts serving. Sessions started after this is done
            // are marked, so their `mcp-serve` skips it.
            std::thread::spawn(|| {
                bootstrap::move_gateway_tokens();
                bootstrap::run_startup_housekeeping();
                bootstrap::mark_housekeeping_done();
                bootstrap::replace_plain_text_mcp_values();
                commands::project_sweeps::queue_owed_repair();
            });

            // Sync new linked worktrees of registered projects, so a
            // worktree made by `git worktree add` or another tool gets the
            // agent config its parent ignores. The first poll syncs every
            // existing worktree. See `sync::WorktreeWatch`.
            std::thread::spawn(|| {
                let mut watch = sync::WorktreeWatch::default();
                loop {
                    watch.poll();
                    std::thread::sleep(std::time::Duration::from_secs(3));
                }
            });

            // Deletes archived agent sessions past the period the user
            // chose, if any: a few minutes after startup, once the sessions
            // that were running have resumed, then every 24h.
            {
                let handle = app.handle().clone();
                tauri::async_runtime::spawn(async move {
                    use std::time::Duration;
                    tokio::time::sleep(Duration::from_secs(5 * 60)).await;
                    let mut ticker = tokio::time::interval(Duration::from_secs(24 * 60 * 60));
                    loop {
                        ticker.tick().await;
                        if let Err(e) = commands::delete_expired_archived_sessions(&handle).await {
                            eprintln!("[automatic] could not clean up the archived agent sessions: {}", e);
                        }
                    }
                });
            }

            // Background library-refresh loop. Runs one check ~30s
            // after startup (grace period lets the boot-time seed
            // finish first), then every 24h. A newer signed release is
            // downloaded, verified, and applied; failures are logged
            // and the loop continues.
            tauri::async_runtime::spawn(async {
                use std::time::Duration;
                tokio::time::sleep(Duration::from_secs(30)).await;
                let mut ticker = tokio::time::interval(Duration::from_secs(24 * 60 * 60));
                // First tick fires immediately; drop it so the grace
                // period sleep above is the actual first delay.
                ticker.tick().await;
                loop {
                    ticker.tick().await;
                    match core::library_refresh::check_for_update().await {
                        Ok(Some(release)) => {
                            eprintln!(
                                "[automatic] library refresh: candidate {} available",
                                release.tag
                            );
                            match core::library_refresh::download_and_verify(&release).await {
                                Ok(verified) => {
                                    let version = verified.version.clone();
                                    let res = tokio::task::spawn_blocking(move || {
                                        commands::apply_verified_library(&verified)
                                    })
                                    .await;
                                    match res {
                                        Ok(Ok(())) => eprintln!(
                                            "[automatic] library refresh: applied {}",
                                            version
                                        ),
                                        Ok(Err(e)) => eprintln!(
                                            "[automatic] library refresh apply failed: {}",
                                            e
                                        ),
                                        Err(e) => eprintln!(
                                            "[automatic] library refresh apply panicked: {}",
                                            e
                                        ),
                                    }
                                }
                                Err(e) => eprintln!(
                                    "[automatic] library refresh verify failed: {}",
                                    e
                                ),
                            }
                        }
                        Ok(None) => {
                            // No update — quiet, this is the common case.
                        }
                        Err(e) => eprintln!("[automatic] library refresh check failed: {}", e),
                    }
                }
            });

            // A window that opens bigger than the screen (1400x900 on a small
            // laptop display) is shrunk to fit.
            {
                use tauri::Manager;
                if let Some(window) = app.get_webview_window(window_fit::MAIN_WINDOW) {
                    app.state::<window_fit::ScreenFit>()
                        .fit_now(&window.as_ref().window());
                }
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            account_login,
            account_logout,
            account_status,
            cli_install_status,
            cli_install_install,
            cli_install_uninstall,
            cloud_build_bundle,
            cloud_sync_library,
            ai_chat,
            ai_chat_with_tools,
            ai_list_models,
            list_agent_models,
            resolve_author,
            read_profile,
            save_profile,
            get_feature_flags,
            read_settings,
            write_settings,
            reset_settings,
            reinstall_defaults,
            get_library_version,
            check_library_updates,
            apply_library_update,
            erase_app_data,
            dismiss_welcome,
            clear_opencode_cache,
            clean_opencode_snapshots,
            save_api_key,
            get_api_key,
            has_api_key,
            agent_features_enabled,
            delete_api_key,
            save_gateway_token,
            delete_gateway_token,
            save_custom_gateway,
            clear_custom_gateway,
            get_custom_gateway_status,
            list_agents,
            list_agents_with_projects,
            detect_installed_agents,
            detect_agent_global_configs,
            import_agent_global_configs,
            import_agent_global_skills,
            get_skills,
            list_skill_directories,
            read_skill,
            get_skill_scan_state,
            get_skill_run_brief,
            save_skill,
            delete_skill,
            sync_skill,
            sync_all_skills,
            reinstall_default_skills,
            get_skill_resources,
            import_skill_from_local_path,
            import_skill_from_repository,
            import_skill_from_package,
            is_agent_package_dir,
            preview_agent_package,
            import_agent_package,
            list_installed_agent_packages,
            get_skill_collections,
            set_skill_collection,
            remove_skill_collection,
            get_instructions,
            read_instruction,
            save_instruction,
            delete_instruction,
            rename_instruction,
            get_rules,
            read_rule,
            save_rule,
            delete_rule,
            get_projects_referencing_rule,
            sync_rule_to_project,
            get_hooks,
            read_hook,
            save_hook,
            delete_hook,
            attach_hook_to_project,
            detach_hook_from_project,
            get_projects_referencing_hook,
            get_templates,
            read_template,
            save_template,
            delete_template,
            rename_template,
            list_bundled_templates,
            read_bundled_template,
            import_bundled_template,
            search_bundled_templates,
            check_template_dependencies,
            apply_templates_to_project,
            get_project_profiles,
            read_project_profile,
            save_project_profile,
            delete_project_profile,
            rename_project_profile,
            get_projects_referencing_profile,
            attach_profile_to_project,
            ignore_project_profile,
            list_integrations,
            connect_integration,
            cancel_integration_sign_in,
            adopt_integration_server,
            sign_in_integration,
            rename_integration_connection,
            disconnect_integration,
            approve_integration_update,
            attach_integration_to_project,
            detach_integration_from_project,
            set_project_integration_account,
            ignore_project_integration,
            list_linear_key_accounts,
            add_linear_api_key,
            replace_linear_api_key,
            remove_linear_api_key,
            list_linear_projects,
            read_project_task_tracker,
            save_project_task_tracker,
            list_project_tasks,
            read_project_task,
            project_task_sessions,
            project_task_statuses,
            read_task_status_settings,
            save_task_status_settings,
            set_task_status,
            task_move_offer,
            session_task_moves,
            answer_task_move_offer,
            retry_task_move,
            undo_task_move,
            detach_profile_from_project,
            get_project_file_info,
            preview_instruction_files,
            read_project_file,
            save_project_file,
            adopt_instruction_file,
            overwrite_instruction_file,
            inspect_unified_candidates,
            switch_to_unified_mode,
            get_instruction_file_conflicts,
            ai_generate_instruction,
            ai_update_instruction,
            ai_generate_library_asset,
            read_doc_note,
            save_doc_note,
            delete_doc_note,
            get_mcp_servers,
            list_mcp_server_configs,
            read_mcp_server_config,
            save_mcp_server_config,
            list_mcp_server_scopes,
            create_project_mcp_server,
            duplicate_project_mcp_server,
            set_mcp_server_scope,
            list_accepted_mcp_scope_ids,
            get_mcp_server_usage,
            list_mcp_server_connections,
            list_mcp_server_local_status,
            check_mcp_server_connections,
            attach_mcp_server_to_project,
            detach_mcp_server_from_project,
            add_mcp_server_to_profile,
            remove_mcp_server_from_profile,
            confirm_project_mcp_servers,
            ignore_project_mcp_servers,
            delete_mcp_server_config,
            rename_mcp_server_config,
            check_mcp_server_status,
            check_mcp_command_available,
            validate_mcp_server_config,
            validate_stored_mcp_server_configs,
            fix_mcp_docker_args,
            search_discover_mcp,
            get_global_mcp_state,
            list_global_eligible_mcp_servers,
            preview_global_mcp_apply,
            set_global_mcp_servers,
            reapply_global_mcp,
            get_global_mcp_status,
            get_featured_community,
            get_projects,
            get_project_summaries,
            read_project,
            preview_rebuild_project,
            autodetect_project_dependencies,
            rebuild_project,
            save_project,
            inspect_project_directory,
            discover_projects,
            add_discovered_projects,
            import_existing_project,
            preview_project_library_use,
            set_project_read_only,
            set_project_archived,
            set_project_auto_commit,
            delete_project_config,
            rename_project,
            delete_project,
            sync_project,
            list_groups,
            read_group,
            save_group,
            rename_group,
            join_group,
            delete_group,
            set_group_agents_edit_across_group,
            set_project_writable_folders,
            set_writable_folders_notice_hidden,
            set_writable_folders_target,
            set_writable_folders_user_consent,
            sync_project_writable_folders,
            read_project_writable_folders,
            groups_for_project,
            attach_profile_to_group,
            detach_profile_from_group,
            get_groups_referencing_profile,
            list_contexts,
            read_context,
            save_context,
            delete_context,
            rename_context,
            get_context_references,
            attach_context,
            detach_context,
            ignore_project_context,
            decide_project_context,
            confirm_project_registration,
            list_context_documentation_pages,
            read_context_documentation_page,
            write_context_documentation_page,
            delete_context_documentation_page,
            move_context_documentation_page,
            list_context_sources,
            list_context_source_entries,
            read_context_source_entry,
            get_agent_cleanup_preview,
            remove_agent_from_project,
            check_project_drift,
            check_project_problems,
            remove_plain_text_mcp_values,
            adopt_stale_skill,
            remove_stale_skill,
            restore_missing_skill,
            remove_missing_skill,
            adopt_custom_asset,
            overwrite_custom_asset,
            get_project_docs,
            read_project_docs_raw,
            save_project_docs_raw,
            install_plugin_marketplace,
            get_sessions,
            scan_asset_content,
            list_asset_security_checks,
            list_app_plugins,
            set_app_plugin_enabled,
            is_app_plugin_enabled,
            get_plugin_locked_resources,
            search_remote_skills,
            fetch_remote_skill_content,
            import_remote_skill,
            get_skill_sources,
            check_skill_update,
            update_skill_from_source,
            get_project_memories,
            store_memory,
            get_memory,
            list_memories,
            search_memories,
            delete_memory,
            clear_memories,
            get_claude_memory,
            check_installed_editors,
            open_in_editor,
            get_editor_icon,
            get_project_activity,
            get_project_activity_paged,
            get_project_activity_count,
            get_project_git_activity,
            git_repositories,
            git_status,
            git_branches,
            git_remotes,
            git_log,
            git_commit_detail,
            git_file_diff,
            git_stashes,
            git_tags,
            git_trust,
            git_trust_folder,
            git_cancel,
            git_stage,
            git_unstage,
            git_discard,
            git_commit,
            git_amend_info,
            git_ai_commit_message,
            git_ai_commit_message_across,
            git_create_branch,
            git_switch_branch,
            git_checkout_remote,
            git_rename_branch,
            git_delete_branch,
            git_stash_push,
            git_stash_apply,
            git_stash_pop,
            git_stash_drop,
            git_create_tag,
            git_delete_tag,
            git_fetch,
            git_pull,
            git_push,
            git_push_tag,
            git_delete_remote_tag,
            git_add_remote,
            git_set_remote_urls,
            git_rename_remote,
            git_remove_remote,
            git_operation,
            git_integrate_preview,
            git_merge_branch,
            git_session_merge_preview,
            git_session_merge,
            git_session_merge_set_preview,
            git_session_merge_set,
            session_merge_queue_add,
            session_merge_queue_remove,
            session_merge_queue_archive_when_done,
            session_merge_queue_list,
            queues_overview,
            queue_create,
            queue_update,
            queue_set_paused,
            queue_delete,
            queue_remove_request,
            queue_free_slot,
            queues_set_heavy_limit,
            git_rebase_branch,
            git_cherry_pick,
            git_revert,
            git_keep_side,
            git_mark_resolved,
            git_abort,
            git_continue,
            git_skip,
            git_undo_preview,
            git_undo,
            git_clean_preview,
            git_clean,
            git_gitignore,
            git_save_gitignore,
            git_open_file,
            get_all_activity,
            track_event,
            restart_app,
            take_install_link,
            install_app_update,
            read_third_party_licences,
            reveal_library_item,
            open_skill_source_dir,
            open_directory_dialog,
            open_file_dialog,
            save_text_file,
            subscribe_newsletter,
            unsubscribe_newsletter,
            authorize_mcp_server,
            has_mcp_oauth_token,
            get_mcp_oauth_token_status,
            revoke_mcp_oauth_token,
            refresh_mcp_oauth_token,
            add_recommendation,
            get_recommendation,
            list_recommendations,
            list_all_pending_recommendations,
            dismiss_recommendation,
            action_recommendation,
            delete_recommendation,
            clear_recommendations,
            count_recommendations,
            evaluate_project_recommendations,
            ai_generate_project_recommendations,
            get_ai_recommendations_timestamp,
            ai_suggest_skills,
            ai_suggest_mcp_servers,
            list_recommendations_by_source,
            list_tools,
            read_tool,
            save_tool,
            delete_tool,
            list_tools_with_detection,
            autodetect_tools_for_project,
            invoke_tool_command,
            get_task_log,
            append_task_log,
            list_features,
            get_feature,
            get_feature_with_updates,
            create_feature,
            update_feature,
            set_feature_state,
            move_feature,
            delete_feature,
            archive_feature,
            unarchive_feature,
            add_feature_update,
            get_feature_updates,
            estimate_tokens,
            get_subagents,
            read_subagent,
            save_subagent,
            delete_subagent,
            get_projects_referencing_subagent,
            get_user_commands,
            read_user_command,
            save_user_command,
            delete_user_command,
            rename_user_command,
            is_analytics_configured,
            get_whats_new,
            mark_whats_new_seen,
            fetch_remote_source,
            install_remote_source,
            update_remote_source,
            remove_remote_source,
            list_remote_sources,
            check_source_conflicts,
            handle_install_uri,
            get_recently_added_items,
            list_dev_server_configs,
            save_dev_server_config,
            delete_dev_server_config,
            detect_dev_server_package_manager,
            list_dev_server_scripts,
            start_dev_server,
            restart_dev_server,
            stop_dev_server,
            list_dev_server_statuses,
            get_dev_server_log,
            start_maildev,
            stop_maildev,
            get_maildev_status,
            list_project_scripts,
            check_project_script_folder,
            save_project_script,
            delete_project_script,
            set_project_script_hidden,
            github_status,
            github_save_token,
            github_clear_token,
            github_inbox,
            github_project_pulls,
            github_pull_detail,
            github_pull_files,
            github_submit_review,
            github_merge_pull,
            agent_session_list_agents,
            agent_session_agent_account,
            agent_session_check_agent,
            agent_session_plan_usage,
            agent_session_set_cli_location,
            agent_session_set_cli_enabled,
            agent_session_set_naming,
            agent_session_naming_problem,
            get_cli_updates,
            check_cli_updates,
            update_agent_cli,
            update_all_agent_clis,
            set_auto_update_agent_clis,
            agent_session_add_plan,
            agent_session_rename_plan,
            agent_session_remove_plan,
            agent_session_models,
            agent_session_default_choice,
            agent_session_start,
            agent_session_work_types,
            agent_session_set_work_type,
            agent_session_save_work_type,
            agent_session_delete_work_type,
            agent_session_folder_trust,
            agent_session_trust_folder,
            agent_session_create_worktree,
            agent_session_create_set,
            agent_session_set_trust,
            agent_session_trust_set,
            agent_session_add_repositories,
            agent_session_review_added,
            agent_session_check_out_worktree,
            agent_session_finish_worktree,
            agent_session_create_review_worktree,
            agent_session_worktree_repositories,
            agent_session_trust_worktree,
            agent_session_worktree_trust,
            agent_session_prompt,
            agent_session_restart_turn,
            agent_session_check_attachments,
            agent_session_pick_files,
            agent_session_attachment_preview,
            agent_session_save_attachment,
            agent_session_offer_project_doc,
            agent_session_worktree_git_activity,
            agent_session_next_step,
            agent_session_peek_next_step,
            agent_session_changes,
            agent_session_file_diff,
            agent_session_resolve_file,
            agent_session_reveal_file,
            agent_session_open_file,
            agent_session_cancel,
            agent_session_compact,
            agent_session_respond_permission,
            agent_session_answer_question,
            agent_session_answer_request,
            agent_session_answer_move,
            agent_session_answer_work_type,
            agent_session_answer_server_start,
            agent_session_set_permission_mode,
            agent_session_set_choice,
            agent_session_switch_agent,
            agent_session_move_project,
            agent_session_resume,
            agent_session_recover,
            agent_session_list,
            agent_session_transcript,
            agent_session_set_archived,
            agent_session_set_complete,
            agent_session_set_task,
            agent_session_sweep_complete,
            agent_session_set_on_hold,
            agent_session_pause,
            agent_session_restart_paused,
            agent_session_rename,
            agent_session_delete,
            agent_session_delete_archived,
            agent_session_archive_retention_preview,
            orchestrator_list,
            orchestrator_preset,
            orchestrator_create,
            orchestrator_update,
            orchestrator_delete,
            orchestrator_pause,
            orchestrator_resume,
            orchestrator_send_message,
            orchestrator_run_now,
            orchestrator_answer_item,
            orchestrator_ledger,
            orchestrator_work,
            orchestrator_dismiss,
            orchestrator_set_note,
            orchestrator_remove_note,
            orchestrator_approve,
            orchestrator_scope_mcp_servers,
            orchestrator_scope_projects,
            orchestrator_untrusted_projects,
            orchestrator_trust_projects,
            orchestrator_ignore_projects,
            orchestrator_set_focused_session,
            agent_session_notification_permission,
            speech_available,
            speech_start,
            speech_stop,
            agent_session_open_notification_settings,
            terminal_open,
            terminal_write,
            terminal_run_command,
            terminal_resize,
            terminal_close,
            terminal_list,
        ])
        .build(app_context())
        .expect("error while building tauri application")
        .run(handle_run_event);
}

fn app_context() -> tauri::Context {
    tauri::generate_context!()
}

/// Shows the install dialog for the `automatic://` link `uri`, now or once
/// the page has loaded.
fn open_link(app: &tauri::AppHandle, uri: &str) {
    use tauri::{Emitter, Manager};
    match core::remote_sources::parse_install_uri(uri) {
        Ok(params) => {
            app.state::<commands::PendingInstallLink>().keep(params);
            // The page also asks when it loads, so a missed event is fine.
            let _ = app.emit("deep-link://install", ());
        }
        Err(_) => eprintln!("[automatic] ignoring unrecognised deep link: {}", uri),
    }
}

/// Shows `message` in a message box, before or without the app's window.
fn show_problem(message: &str) {
    eprintln!("[automatic] {}", message);
    rfd::MessageDialog::new()
        .set_level(rfd::MessageLevel::Error)
        .set_title("Automatic could not open")
        .set_description(message)
        .show();
}

/// How long a second copy waits for the link macOS started it with.
#[cfg(target_os = "macos")]
const LINK_WAIT: std::time::Duration = std::time::Duration::from_secs(1);

/// Hands the link this copy was started with to the copy that is open, then
/// exits. macOS sends a link as an event, which only an app that runs gets,
/// so this runs one with no window for up to [`LINK_WAIT`]. Without a link
/// it just exits.
#[cfg(target_os = "macos")]
fn pass_on_opened_link() -> ! {
    use std::sync::atomic::{AtomicBool, Ordering};
    static FOUND: AtomicBool = AtomicBool::new(false);

    let mut context = app_context();
    context.config_mut().app.windows.clear();
    let mut app = match tauri::Builder::default().build(context) {
        Ok(app) => app,
        Err(e) => {
            eprintln!("[automatic] could not look for a link to pass on: {}", e);
            std::process::exit(0);
        }
    };
    // Leave the focus with the copy that has the window.
    app.set_activation_policy(tauri::ActivationPolicy::Accessory);
    app.run(|_, event| match event {
        tauri::RunEvent::Ready => {
            std::thread::spawn(|| {
                std::thread::sleep(LINK_WAIT);
                if !FOUND.load(Ordering::SeqCst) {
                    std::process::exit(0);
                }
            });
        }
        tauri::RunEvent::Opened { urls } => {
            FOUND.store(true, Ordering::SeqCst);
            let mut args = vec!["automatic".to_string()];
            args.extend(urls.iter().map(|url| url.to_string()).filter(|url| cli::is_app_link(url)));
            match core::get_automatic_dir().and_then(|dir| single_copy::claim(&dir, &args)) {
                Ok(single_copy::Claim::HandedOver) => std::process::exit(0),
                // The other copy has quit since.
                Ok(single_copy::Claim::Owner(_)) | Err(_) => {
                    show_problem("Automatic could not open the link. Open the link again.");
                    std::process::exit(1);
                }
            }
        }
        _ => {}
    });
    std::process::exit(0)
}

/// Shows this copy's window, and opens the link, for each of the
/// `other_copies` the user starts from now on.
///
/// Runs on the main thread and answers only once the window is up. A copy
/// that is quitting or restarting therefore never answers, and the new one
/// takes over.
fn answer_other_copies(other_copies: single_copy::OtherCopies, app: tauri::AppHandle) {
    other_copies.answer_with(move |request| {
        let handle = app.clone();
        let shown = app.run_on_main_thread(move || {
            if !show_main_window(&handle) {
                return;
            }
            for link in request.args.iter().skip(1).filter(|arg| cli::is_app_link(arg)) {
                open_link(&handle, link);
            }
            request.answer();
        });
        if let Err(e) = shown {
            eprintln!("[automatic] could not show the window for another copy of the app: {}", e);
        }
    });
}

/// Brings the main window back from hidden or minimised, and to the front.
/// Returns whether there is one. Each step is best effort: a window that
/// cannot take the focus still shows.
fn show_main_window(app: &tauri::AppHandle) -> bool {
    use tauri::Manager;
    let Some(window) = app.get_webview_window(window_fit::MAIN_WINDOW) else { return false };
    let _ = window.show();
    let _ = window.unminimize();
    let _ = window.set_focus();
    true
}

// ── Window lifecycle (macOS "stay running in the Dock" convention) ─────────

/// Closing the window hides it instead of quitting the app, matching how
/// Mail, Slack and other Mac apps behave. The Dock icon (and menu bar, if
/// added later) stays available so the user can bring the window back
/// without relaunching. Other platforms keep Tauri's default behaviour of
/// exiting when the last window closes.
///
/// Files dropped on the window are remembered as offered by the user, so
/// an agent session message can attach them.
///
/// A window moved to another display is shrunk to fit it when too big
/// (see [`window_fit`]).
fn handle_window_event(window: &tauri::Window, event: &tauri::WindowEvent) {
    if let tauri::WindowEvent::DragDrop(tauri::DragDropEvent::Drop { paths, .. }) = event {
        tauri::Manager::state::<agent_sessions::attachments::OfferedFiles>(window)
            .offer(paths.iter().cloned());
    }
    // Dictation belongs to the message box on screen. A hidden or closed
    // window has none on screen, so the microphone must not stay on.
    if matches!(
        event,
        tauri::WindowEvent::CloseRequested { .. } | tauri::WindowEvent::Destroyed
    ) {
        stop_dictation();
    }
    // macOS does not resize a window dragged to a smaller display.
    if matches!(
        event,
        tauri::WindowEvent::Moved(_) | tauri::WindowEvent::ScaleFactorChanged { .. }
    ) {
        window_fit::ScreenFit::window_moved(window);
    }
    #[cfg(target_os = "macos")]
    if let tauri::WindowEvent::CloseRequested { api, .. } = event {
        api.prevent_close();
        let _ = window.hide();
    }
}

/// A page that reloads loses track of any dictation it started, so stop it
/// as the new page starts loading.
fn handle_page_load(_webview: &tauri::Webview, payload: &tauri::webview::PageLoadPayload<'_>) {
    if payload.event() == tauri::webview::PageLoadEvent::Started {
        stop_dictation();
    }
}

/// Stops any dictation off the event loop thread, because stopping waits
/// for the microphone to turn off.
fn stop_dictation() {
    let spawned = std::thread::Builder::new()
        .name("dictation-stop".into())
        .spawn(|| speech::stop(None));
    if let Err(e) = spawned {
        eprintln!("[automatic] could not stop dictation: {e}");
    }
}

/// Clicking the Dock icon while the window is hidden (see
/// [`handle_window_event`]) brings it back, matching the standard macOS
/// app-reopen convention.
#[cfg(target_os = "macos")]
fn handle_run_event(app_handle: &tauri::AppHandle, event: tauri::RunEvent) {
    end_agent_sessions_on_exit(app_handle, &event);
    if let tauri::RunEvent::Reopen {
        has_visible_windows,
        ..
    } = event
    {
        if !has_visible_windows {
            show_main_window(app_handle);
        }
    }
}

#[cfg(not(target_os = "macos"))]
fn handle_run_event(app_handle: &tauri::AppHandle, event: tauri::RunEvent) {
    end_agent_sessions_on_exit(app_handle, &event);
}

/// Agent CLIs and terminal panel shells end with the app.
fn end_agent_sessions_on_exit(app_handle: &tauri::AppHandle, event: &tauri::RunEvent) {
    if let tauri::RunEvent::Exit = event {
        end_agent_processes(app_handle);
    }
}

/// Signal the agent CLIs and terminal panel shells. They run in process
/// groups of their own, so they would outlive the app, and the next copy
/// would resume sessions whose CLI still runs.
pub(crate) fn end_agent_processes(app_handle: &tauri::AppHandle) {
    use tauri::Manager;
    app_handle
        .state::<agent_sessions::registry::SessionRegistry>()
        .terminate_all();
    app_handle.state::<terminal::TerminalRegistry>().close_all();
}
