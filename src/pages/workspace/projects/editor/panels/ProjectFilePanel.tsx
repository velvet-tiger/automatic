import { uiText } from "../../../../../lib/i18n";
// Extracted verbatim from ProjectEditor.tsx (Phase 2E — behavior-preserving).

import { saveProject } from "../../../../../lib/projectSaves";
import { useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { ask } from "@tauri-apps/plugin-dialog";
import { Check, Edit2, Eye, FileText, Files, LayoutTemplate, Plus, RefreshCw, Sparkles, SplitSquareHorizontal } from "lucide-react";
import { LineNumberedTextarea } from "../../../../../components/LineNumberedTextarea";
import { MarkdownPreview } from "../../../../../components/MarkdownPreview";
import { TokenPill } from "../../../../../components/TokenPill";
import { InstructionPreviewModal } from "../InstructionPreviewModal";
import type { Project, ProjectFileInfo, UnifiedCandidate, UnifiedInspection } from "../../types";

interface ProjectFilePanelProps {
  project: Project;
  setProject: (next: Project) => void;
  setDirty: (v: boolean) => void;
  /** local_key of the open project; null while creating. */
  selectedKey: string | null;
  projectFiles: ProjectFileInfo[];
  activeProjectFile: string | null;
  setActiveProjectFile: (v: string | null) => void;
  projectFileContent: string;
  setProjectFileContent: (v: string) => void;
  projectFileEditing: boolean;
  setProjectFileEditing: (v: boolean) => void;
  projectFileDirty: boolean;
  setProjectFileDirty: (v: boolean) => void;
  projectFileSaving: boolean;
  projectFileGenerating: boolean;
  projectFileUpdating: boolean;
  agentFeaturesEnabled: boolean;
  availableTemplates: string[];
  showTemplatePicker: boolean;
  setShowTemplatePicker: (v: boolean) => void;
  loadProjectFiles: (name: string) => Promise<void>;
  loadProjectFileContent: (name: string, filename: string) => Promise<void>;
  notifyProjectUpdated: () => void;
  handleGenerateInstruction: () => void | Promise<void>;
  handleUpdateInstruction: () => void | Promise<void>;
  handleSaveProjectFile: () => void | Promise<void>;
  handleApplyTemplate: (template: string) => void | Promise<void>;
  setUnifiedSourcePicker: (v: UnifiedCandidate[] | null) => void;
}

export function ProjectFilePanel(props: ProjectFilePanelProps) {
  const {
    project, setProject, setDirty, selectedKey,
    projectFiles, activeProjectFile, setActiveProjectFile,
    projectFileContent, setProjectFileContent,
    projectFileEditing, setProjectFileEditing,
    projectFileDirty, setProjectFileDirty,
    projectFileSaving, projectFileGenerating, projectFileUpdating,
    agentFeaturesEnabled,
    availableTemplates, showTemplatePicker, setShowTemplatePicker,
    loadProjectFiles, loadProjectFileContent, notifyProjectUpdated,
    handleGenerateInstruction, handleUpdateInstruction, handleSaveProjectFile, handleApplyTemplate,
    setUnifiedSourcePicker,
  } = props;
  const [showPreview, setShowPreview] = useState(false);

  return (
    <>
      {project.directory && project.agents.length > 0 ? (
        <div className="flex-1 flex flex-col min-h-0">
          {/* Mode toggle bar */}
          <div className="flex items-center gap-3 px-4 py-2.5 border-b border-border-strong/40 bg-bg-input/30 flex-shrink-0">
            <span className="text-[11px] text-text-muted">{uiText("Mode:")}</span>
            <div className="flex rounded overflow-hidden border border-border-strong/40">
              <button
                onClick={async () => {
                  if (project.instruction_mode === "unified" || !selectedKey) {
                    return;
                  }
                  let inspection: UnifiedInspection;
                  try {
                    const raw = await invoke<string>("inspect_unified_candidates", {
                      name: selectedKey,
                    });
                    inspection = JSON.parse(raw) as UnifiedInspection;
                  } catch (e) {
                    console.error("inspect_unified_candidates failed", e);
                    return;
                  }
                  if (inspection.candidates.length === 0) {
                    const updated = { ...project, instruction_mode: "unified", updated_at: new Date().toISOString() };
                    setProject(updated);
                    setDirty(false);
                    await saveProject(selectedKey, JSON.stringify(updated, null, 2));
                    await loadProjectFiles(selectedKey);
                    notifyProjectUpdated();
                    return;
                  }
                  setUnifiedSourcePicker(inspection.candidates);
                }}
                className={`flex items-center gap-1.5 px-2.5 py-1 text-[11px] font-medium transition-colors ${
                  (project.instruction_mode || "per-agent") === "unified"
                    ? "bg-brand text-white"
                    : "bg-bg-sidebar text-text-muted hover:text-text-base"
                }`}
              >
                <Files size={11} />
                {uiText("Unified")}
              </button>
              <button
                onClick={async () => {
                  if (project.instruction_mode !== "per-agent" && selectedKey) {
                    const updated = { ...project, instruction_mode: "per-agent", updated_at: new Date().toISOString() };
                    setProject(updated);
                    setDirty(false);
                    await saveProject(selectedKey, JSON.stringify(updated, null, 2));
                    await loadProjectFiles(selectedKey);
                    notifyProjectUpdated();
                  }
                }}
                className={`flex items-center gap-1.5 px-2.5 py-1 text-[11px] font-medium transition-colors ${
                  (project.instruction_mode || "per-agent") === "per-agent"
                    ? "bg-brand text-white"
                    : "bg-bg-sidebar text-text-muted hover:text-text-base"
                }`}
              >
                <SplitSquareHorizontal size={11} />
                {uiText("Per Agent")}
              </button>
            </div>
            {(project.instruction_mode || "per-agent") === "unified" && projectFiles.length > 0 && projectFiles[0]!.target_files && (
              <span className="text-[10px] text-text-muted">
                {uiText("Writes to:")} {projectFiles[0]!.target_files.join(", ")}
              </span>
            )}
            {selectedKey && (
              <button
                onClick={() => setShowPreview(true)}
                className="ml-auto flex items-center gap-1.5 px-2.5 py-1 text-[11px] font-medium text-text-muted hover:text-text-base hover:bg-bg-sidebar rounded border border-border-strong/40 transition-colors"
                title={uiText("See each instruction file as the next sync writes it, with every rule added")}
              >
                <Eye size={11} />
                {uiText("Preview")}
              </button>
            )}
          </div>
          {showPreview && selectedKey && (
            <InstructionPreviewModal
              projectKey={selectedKey}
              hasUnsavedEdits={projectFileDirty}
              onClose={() => setShowPreview(false)}
            />
          )}

          <div className="flex-1 flex min-h-0">
          {/* File sidebar — hidden in unified mode */}
          {(project.instruction_mode || "per-agent") === "per-agent" && projectFiles.length > 0 && (
            <div className="w-52 flex-shrink-0 border-r border-border-strong/40 bg-bg-input/50 flex flex-col">
              <div className="h-9 px-3 border-b border-border-strong/40 flex items-center justify-between">
                <span className="text-[11px] font-semibold text-text-muted tracking-wider uppercase">{uiText("Files")}</span>
                <button
                  onClick={() => setShowTemplatePicker(!showTemplatePicker)}
                  className="text-text-muted hover:text-text-base p-0.5 hover:bg-bg-sidebar rounded transition-colors"
                  title={uiText("Start from template")}
                >
                  <LayoutTemplate size={12} />
                </button>
              </div>
              <div className="flex-1 overflow-y-auto py-1.5 custom-scrollbar">
                <ul className="space-y-0.5 px-1.5">
                  {projectFiles.map((f) => (
                    <li key={f.filename}>
                      <button
                        onClick={async () => {
                          if (projectFileDirty && !(await ask(uiText("Discard unsaved changes?"), { title: uiText("Unsaved Changes"), kind: "warning" }))) return;
                          setActiveProjectFile(f.filename);
                          if (selectedKey) await loadProjectFileContent(selectedKey, f.filename);
                        }}
                        className={`w-full text-left px-2.5 py-1.5 rounded-md text-[13px] font-medium transition-colors flex items-center gap-2 ${
                          activeProjectFile === f.filename
                            ? "bg-bg-sidebar text-text-base"
                            : "text-text-muted hover:bg-bg-sidebar/50 hover:text-text-base"
                        }`}
                      >
                        <FileText size={13} className={activeProjectFile === f.filename ? "text-text-base" : f.exists ? "text-text-muted" : "text-text-muted"} />
                        <div className="min-w-0">
                          <div className={`truncate ${!f.exists ? "opacity-50" : ""}`}>{f.filename}</div>
                          <div className="text-[10px] text-text-muted truncate">{f.agents.join(", ")}</div>
                        </div>
                      </button>
                    </li>
                  ))}
                </ul>
              </div>
              {showTemplatePicker && availableTemplates.length > 0 && (
                <div className="border-t border-border-strong/40 p-2">
                  <p className="text-[10px] text-text-muted mb-1.5">{uiText("Apply template:")}</p>
                  <div className="space-y-0.5">
                    {availableTemplates.map((t) => (
                      <button
                        key={t}
                        onClick={() => handleApplyTemplate(t)}
                        className="w-full text-left px-2 py-1 text-[12px] bg-bg-sidebar hover:bg-brand text-text-base hover:text-white rounded transition-colors flex items-center gap-1.5"
                      >
                        <LayoutTemplate size={10} />
                        {t}
                      </button>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}

          {/* Editor area */}
          {projectFiles.length > 0 && activeProjectFile ? (() => {
            const activeFile = projectFiles.find(f => f.filename === activeProjectFile);
            const fileExists = activeFile?.exists ?? false;

            if (activeFile?.imports) {
              const importedFile = activeFile.imports;
              const canOpen = projectFiles.some(f => f.filename === importedFile);
              return (
                <div className="flex-1 flex flex-col items-center justify-center text-center p-8">
                  <div className="w-12 h-12 mx-auto mb-4 rounded-full border border-dashed border-border-strong flex items-center justify-center text-text-muted">
                    <FileText size={20} strokeWidth={1.5} />
                  </div>
                  <h3 className="text-[14px] font-medium text-text-base mb-1">
                    {activeFile.filename} {uiText("imports")} {importedFile}
                  </h3>
                  <p className="text-[13px] text-text-muted mb-5 max-w-xs">
                    {uiText("Automatic writes this file as one line, @")}{importedFile}{uiText(". Edit")} {importedFile} {uiText("instead.")}
                  </p>
                  {canOpen && (
                    <button
                      onClick={async () => {
                        if (projectFileDirty && !(await ask(uiText("Discard unsaved changes?"), { title: uiText("Unsaved Changes"), kind: "warning" }))) return;
                        setProjectFileEditing(false);
                        setActiveProjectFile(importedFile);
                        if (selectedKey) await loadProjectFileContent(selectedKey, importedFile);
                      }}
                      className="px-3 py-1.5 bg-bg-sidebar hover:bg-surface text-text-base text-[12px] font-medium rounded border border-border-strong/40 transition-colors flex items-center gap-1.5"
                    >
                      <FileText size={12} /> {uiText("Open")} {importedFile}
                    </button>
                  )}
                </div>
              );
            }

            if (!fileExists && !projectFileEditing) {
              return (
                <div className="flex-1 flex flex-col items-center justify-center text-center p-8">
                  <div className="w-12 h-12 mx-auto mb-4 rounded-full border border-dashed border-border-strong flex items-center justify-center text-text-muted">
                    <FileText size={20} strokeWidth={1.5} />
                  </div>
                  <h3 className="text-[14px] font-medium text-text-base mb-1">
                    {activeProjectFile === "_unified" ? uiText("Shared File") : activeProjectFile}
                  </h3>
                  <p className="text-[13px] text-text-muted mb-5 max-w-xs">
                    {uiText("This file doesn't exist yet. Create it to provide project instructions for")} {activeFile?.agents.join(" & ")}.
                  </p>
                  <div className="flex items-center gap-2">
                    <span className="relative group/keytip">
                      <button
                        onClick={handleGenerateInstruction}
                        disabled={projectFileGenerating || !agentFeaturesEnabled}
                        className="px-3 py-1.5 bg-brand hover:bg-brand-hover text-white text-[12px] font-medium rounded shadow-sm transition-colors flex items-center gap-1.5 disabled:opacity-50 disabled:cursor-not-allowed"
                      >
                        <Sparkles size={12} className={projectFileGenerating ? "animate-pulse" : ""} />
                        {projectFileGenerating ? uiText("Generating…") : uiText("Generate with AI")}
                      </button>
                      {!agentFeaturesEnabled && (
                        <span className="pointer-events-none absolute bottom-full left-1/2 -translate-x-1/2 mb-1.5 whitespace-nowrap rounded bg-bg-input-dark border border-border-strong/40 px-2 py-1 text-[11px] text-text-base shadow-md opacity-0 group-hover/keytip:opacity-100 transition-opacity z-10">
                          {uiText("Enable Agent features to access")}
                        </span>
                      )}
                    </span>
                    <button
                      onClick={() => {
                        setProjectFileContent("");
                        setProjectFileEditing(true);
                        setProjectFileDirty(true);
                      }}
                      className="px-3 py-1.5 bg-bg-sidebar hover:bg-surface text-text-base text-[12px] font-medium rounded border border-border-strong/40 transition-colors flex items-center gap-1.5"
                    >
                      <Plus size={12} /> {uiText("Create File")}
                    </button>
                    {availableTemplates.length > 0 && (
                      <button
                        onClick={() => setShowTemplatePicker(!showTemplatePicker)}
                        className="px-3 py-1.5 bg-bg-sidebar hover:bg-surface text-text-base text-[12px] font-medium rounded border border-border-strong/40 transition-colors flex items-center gap-1.5"
                      >
                        <LayoutTemplate size={12} /> {uiText("From Template")}
                      </button>
                    )}
                  </div>
                  {showTemplatePicker && availableTemplates.length > 0 && (
                    <div className="mt-3 p-2 bg-bg-input rounded-md border border-border-strong/40">
                      <div className="flex flex-wrap gap-1.5">
                        {availableTemplates.map((t) => (
                          <button
                            key={t}
                            onClick={() => handleApplyTemplate(t)}
                            className="px-2 py-1 text-[12px] bg-bg-sidebar hover:bg-brand text-text-base hover:text-white rounded transition-colors flex items-center gap-1.5"
                          >
                            <LayoutTemplate size={10} />
                            {t}
                          </button>
                        ))}
                      </div>
                    </div>
                  )}
                </div>
              );
            }

            return (
              <div className="flex-1 flex min-w-0 min-h-0">
                <div className="flex-1 flex flex-col min-w-0">
                  <div className="flex items-center justify-between px-4 h-9 bg-bg-input border-b border-border-strong/40 flex-shrink-0">
                    <div className="flex items-center gap-2 min-w-0">
                      <span className="text-[11px] text-text-muted">
                        {activeProjectFile === "_unified"
                          ? <>{projectFileEditing ? uiText("Editing") : ""}{projectFileDirty ? uiText(" (unsaved)") : ""}</>
                          : <>{activeProjectFile}{!fileExists ? uiText(" (new)") : ""}{projectFileEditing ? uiText(" — Editing") : ""}{projectFileDirty ? uiText(" (unsaved)") : ""}</>
                        }
                      </span>
                      <TokenPill text={projectFileContent} />
                    </div>
                    <div className="flex items-center gap-1.5">
                      {(fileExists || projectFileContent.trim().length > 0) && (
                        <span className="relative group/keytip">
                          <button
                            onClick={handleUpdateInstruction}
                            disabled={projectFileUpdating || projectFileGenerating || projectFileSaving || !agentFeaturesEnabled || !projectFileContent.trim()}
                            className="flex items-center gap-1 px-2 py-0.5 text-[11px] text-text-muted hover:text-text-base hover:bg-bg-sidebar rounded transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
                          >
                            <RefreshCw size={10} className={projectFileUpdating ? "animate-spin text-brand" : ""} />
                            {projectFileUpdating ? uiText("Updating…") : uiText("Update")}
                          </button>
                          {!agentFeaturesEnabled && (
                            <span className="pointer-events-none absolute bottom-full left-1/2 -translate-x-1/2 mb-1.5 whitespace-nowrap rounded bg-bg-input-dark border border-border-strong/40 px-2 py-1 text-[11px] text-text-base shadow-md opacity-0 group-hover/keytip:opacity-100 transition-opacity z-10">
                              {uiText("Enable Agent features to access")}
                            </span>
                          )}
                        </span>
                      )}
                      <span className="relative group/keytip">
                        <button
                          onClick={handleGenerateInstruction}
                          disabled={projectFileGenerating || projectFileSaving || !agentFeaturesEnabled}
                          className="flex items-center gap-1 px-2 py-0.5 text-[11px] text-text-muted hover:text-text-base hover:bg-bg-sidebar rounded transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
                        >
                          <Sparkles size={10} className={projectFileGenerating ? "animate-pulse text-brand" : ""} />
                          {projectFileGenerating ? uiText("Generating…") : uiText("Generate")}
                        </button>
                        {!agentFeaturesEnabled && (
                          <span className="pointer-events-none absolute bottom-full left-1/2 -translate-x-1/2 mb-1.5 whitespace-nowrap rounded bg-bg-input-dark border border-border-strong/40 px-2 py-1 text-[11px] text-text-base shadow-md opacity-0 group-hover/keytip:opacity-100 transition-opacity z-10">
                            {uiText("Enable Agent features to access")}
                          </span>
                        )}
                      </span>
                      <span className="w-px h-3 bg-border-strong/40" />
                      {!projectFileEditing ? (
                        <button
                          onClick={() => setProjectFileEditing(true)}
                          className="flex items-center gap-1 px-2 py-0.5 text-[11px] text-text-muted hover:text-text-base hover:bg-bg-sidebar rounded transition-colors"
                        >
                          <Edit2 size={10} /> {uiText("Edit")}
                        </button>
                      ) : (
                        <>
                          <button
                            onClick={() => {
                              setProjectFileEditing(false);
                              if (projectFileDirty && selectedKey && activeProjectFile) {
                                if (fileExists) {
                                  loadProjectFileContent(selectedKey, activeProjectFile);
                                } else {
                                  setProjectFileContent("");
                                  setProjectFileDirty(false);
                                }
                              }
                            }}
                            className="px-2 py-0.5 text-[11px] text-text-muted hover:text-text-base hover:bg-bg-sidebar rounded transition-colors"
                          >
                            {uiText("Cancel")}
                          </button>
                          <button
                            onClick={handleSaveProjectFile}
                            disabled={!projectFileDirty || projectFileSaving}
                            className="flex items-center gap-1 px-2 py-0.5 text-[11px] bg-brand hover:bg-brand-hover text-white rounded transition-colors disabled:opacity-50 disabled:cursor-not-allowed"
                          >
                            <Check size={10} /> {projectFileSaving ? uiText("Saving...") : uiText("Save")}
                          </button>
                        </>
                      )}
                    </div>
                  </div>

                  {projectFileEditing ? (
                    <LineNumberedTextarea
                      value={projectFileContent}
                      onChange={(v) => {
                        setProjectFileContent(v);
                        setProjectFileDirty(true);
                      }}
                      className="flex-1 min-h-0"
                      placeholder={uiText("Write your project instructions here...")}
                    />
                  ) : (
                    <div className="flex-1 overflow-y-auto custom-scrollbar bg-bg-base min-h-0">
                      {projectFileContent
                        ? <MarkdownPreview content={projectFileContent} />
                        : <span className="block p-4 text-[13px] text-text-muted italic">{uiText("Empty file.")}</span>
                      }
                    </div>
                  )}
                </div>
              </div>
            );
          })() : (
            <div className="flex-1 flex items-center justify-center">
              <p className="text-[13px] text-text-muted italic">{uiText("No project files configured. Add agent tools on the Agents tab first.")}</p>
            </div>
          )}
          </div>
        </div>
      ) : (
        <div className="flex-1 flex items-center justify-center">
          <p className="text-[13px] text-text-muted italic">
            {uiText("Set a project directory and add agent tools on the Details and Agents tabs to manage project files.")}
          </p>
        </div>
      )}
    </>
  );
}
