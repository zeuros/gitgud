/*
 * GitGud - A Git GUI client
 * Copyright (C) 2026 zeuros
 *
 * This program is free software: you can redistribute it and/or modify
 * it under the terms of the GNU General Public License as published by
 * the Free Software Foundation, either version 3 of the License, or
 * (at your option) any later version.
 *
 * This program is distributed in the hope that it will be useful,
 * but WITHOUT ANY WARRANTY; without even the implied warranty of
 * MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the
 * GNU General Public License for more details.
 *
 * You should have received a copy of the GNU General Public License
 * along with this program. If not, see <https://www.gnu.org/licenses/>.
 */

import {computed, effect, inject, Injectable, signal, untracked} from '@angular/core';
import {ConfirmationService} from 'primeng/api';
import {DialogService} from 'primeng/dynamicdialog';
import {CurrentRepoStore} from '../stores/current-repo.store';
import {LlmSessionsService} from './llm-sessions.service';
import {GitWorkflowService} from './git-workflow.service';
import {WorktreeContextMenuService} from './worktree-context-menu.service';
import {ToastService} from './toast.service';
import {withoutTrailingSlash} from '../utils/worktree-utils';
import {
  agentTaskName, agentWorktreePath, excludingAgentWorktrees, TASK_NAMING_PROMPT, type TemporaryWorktree, uniqueAgentName, withCommitStyles,
} from '../utils/agent-worktree-utils';
import {openNewAgentDialog} from '../components/dialogs/new-agent-dialog/new-agent-dialog.component';
import {GitApiService} from './git/git-api.service';
import {SettingsService} from './settings.service';

const TEMPORARY_WORKTREES_KEY = 'agent-temporary-worktrees';

/**
 * Starts Claude on a task in a linked worktree and branch named after it.
 * When that agent ends, asks whether to keep the worktree or remove it, keeping its branch.
 */
@Injectable({providedIn: 'root'})
export class AgentWorktreeService {

  private currentRepo = inject(CurrentRepoStore);
  private llmSessions = inject(LlmSessionsService);
  private gitWorkflow = inject(GitWorkflowService);
  private worktreeContextMenu = inject(WorktreeContextMenuService);
  private dialog = inject(DialogService);
  private confirmation = inject(ConfirmationService);
  private toast = inject(ToastService);
  private gitApi = inject(GitApiService);
  private settings = inject(SettingsService);

  private isAsking = signal(false);
  private temporaryWorktrees = signal<TemporaryWorktree[]>(JSON.parse(localStorage.getItem(TEMPORARY_WORKTREES_KEY) ?? '[]'));

  private mainWorktreePath = computed(() => this.currentRepo.worktrees().find(worktree => worktree.isMain)?.path);
  private currentRepoTemporaryWorktrees = computed(() => {
    const repoId = this.currentRepo.id();
    return this.temporaryWorktrees().filter(temporaryWorktree => temporaryWorktree.repoId === repoId);
  });
  private endedAgentWorktree = computed(() => {
    if (!this.llmSessions.hasReadSessions()) return undefined;
    const runningPids = new Set(this.llmSessions.sessions().map(session => session.pid));
    return this.currentRepoTemporaryWorktrees().find(temporaryWorktree => !runningPids.has(temporaryWorktree.pid));
  });

  constructor() {
    effect(() => localStorage.setItem(TEMPORARY_WORKTREES_KEY, JSON.stringify(this.temporaryWorktrees())));
    effect(() => {
      const temporaryWorktree = this.endedAgentWorktree();
      if (temporaryWorktree && !this.isAsking()) untracked(() => this.askAfterAgentEnded(temporaryWorktree));
    });
  }

  /** Asks for a prompt, has Claude name the task, then starts Claude on it in a new worktree and branch of that name */
  startWorktreeAgent() {
    const mainWorktreePath = this.mainWorktreePath();
    const repoId = this.currentRepo.id();
    if (!mainWorktreePath || !repoId) return;

    openNewAgentDialog(this.dialog).subscribe(async prompt => {
      if (!prompt) return;

      this.toast.info('Naming the task…');
      const name = agentTaskName(await this.askTaskName(prompt), prompt);
      const branchNames = new Set(this.currentRepo.branches().map(branch => branch.name));
      const uniqueName = await uniqueAgentName(name, candidate => branchNames.has(`agent/${candidate}`)
        || window.tauri.fs.exists(agentWorktreePath(mainWorktreePath, candidate)).catch(() => false));
      const branchName = `agent/${uniqueName}`;
      const worktreePath = agentWorktreePath(mainWorktreePath, branchName);

      await this.excludeAgentWorktrees();
      this.gitWorkflow.runAndRefresh(['worktree', 'add', '-b', branchName, worktreePath, 'HEAD'], `Worktree created at ${worktreePath}, on ${branchName}`)
        .subscribe(async () => {
          const pid = await this.llmSessions.startAgentIn({tool: 'claude', cwd: worktreePath}, [this.withCommitStyles(prompt)], "Couldn't start Claude");
          if (pid !== undefined)
            this.temporaryWorktrees.update(temporaryWorktrees => [...temporaryWorktrees, {repoId, pid, tool: 'claude', worktreePath, branchName}]);
        });
    });
  }

  /** Whether the agent was started in, or moved to, a linked worktree GitGud created for it */
  isTemporaryWorktreeAgent = (pid: number | undefined) =>
    pid !== undefined && this.currentRepoTemporaryWorktrees().some(temporaryWorktree => temporaryWorktree.pid === pid);

  /** Stops the agent, then removes its worktree, keeping its branch */
  async finish(pid: number) {
    const temporaryWorktree = this.currentRepoTemporaryWorktrees().find(candidate => candidate.pid === pid);
    if (!temporaryWorktree) return;
    const {worktreePath, branchName} = temporaryWorktree;

    // Forgotten first, so its end doesn't ask what to do with the worktree
    this.forget(temporaryWorktree);
    this.llmSessions.closeSession();
    try {
      await window.tauri.pty.kill(pid);
    } catch (error: unknown) {
      this.temporaryWorktrees.update(temporaryWorktrees => [...temporaryWorktrees, temporaryWorktree]);
      this.toast.err(`Couldn't stop the agent: ${error}`);
      return;
    }

    this.worktreeContextMenu.removeWorktree(worktreePath, `Removed worktree at ${worktreePath}, kept ${branchName}`).subscribe();
  }

  private withCommitStyles = (prompt: string) => withCommitStyles(prompt, {
    gitmoji: this.settings.agentUsesGitmoji(), conventionalCommits: this.settings.agentUsesConventionalCommits(),
  });

  // Claude's answer, empty when it fails. Run outside the repo, so this session isn't listed among its ended ones
  private async askTaskName(prompt: string) {
    const {stdout, status} = await window.tauri.spawnSync('claude', ['-p', '--model', 'haiku', TASK_NAMING_PROMPT + prompt], {cwd: await window.tauri.tempDir()})
      .catch(() => ({stdout: '', status: 1}));
    return status === 0 ? stdout : '';
  }

  // The agents' worktrees are inside the main worktree: they shouldn't show as untracked there
  private async excludeAgentWorktrees() {
    const excludePath = `${(await this.gitApi.gitDirs()).commonDir}/info/exclude`;
    const exclude = await window.tauri.fs.readFile(excludePath).catch(() => '');
    const excluded = excludingAgentWorktrees(exclude);
    if (excluded !== undefined) await window.tauri.fs.writeFile(excludePath, excluded).catch(() => undefined);
  }

  // Skips a worktree removed meanwhile. Closing the dialog keeps the worktree, as "Keep going" does
  private askAfterAgentEnded(temporaryWorktree: TemporaryWorktree) {
    const {tool, worktreePath, branchName} = temporaryWorktree;
    if (!this.currentRepo.worktrees().some(worktree => worktree.path === withoutTrailingSlash(worktreePath))) {
      this.forget(temporaryWorktree);
      return;
    }

    this.isAsking.set(true);
    this.confirmation.confirm({
      header: 'Agent ended',
      message: `${tool} ended. Its worktree ${worktreePath}, on ${branchName}: remove it and keep the branch, or keep going there?`,
      acceptLabel: 'Remove worktree, keep branch',
      rejectLabel: 'Keep going',
      rejectButtonStyleClass: 'p-button-secondary p-button-text',
      defaultFocus: 'accept',
      accept: () => {
        this.forget(temporaryWorktree);
        this.isAsking.set(false);
        this.worktreeContextMenu.removeWorktree(worktreePath, `Removed worktree at ${worktreePath}, kept ${branchName}`).subscribe();
      },
      reject: () => {
        this.forget(temporaryWorktree);
        this.isAsking.set(false);
      },
    });
  }

  private forget(...forgotten: TemporaryWorktree[]) {
    this.temporaryWorktrees.update(temporaryWorktrees => temporaryWorktrees.filter(temporaryWorktree => !forgotten.includes(temporaryWorktree)));
  }
}
