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

import {computed, effect, inject, Injectable, linkedSignal, type Signal, signal, untracked} from '@angular/core';
import {from, interval, Observable, startWith, switchMap, tap} from 'rxjs';
import type {TranscriptMatch} from '../../typings';
import {toObservable, toSignal} from '@angular/core/rxjs-interop';
import {CurrentRepoStore} from '../stores/current-repo.store';
import {gitgudClaudeAgents, type GitgudClaudeAgent, isSameSession, type LlmSession, llmConsoles, llmSessionsByWorktree, parseClaudeStatus, parseSubagent} from '../utils/llm-session-utils';
import {claudeProjectDirName} from '../utils/claude-transcript-utils';
import {ToastService} from './toast.service';
import {AgentTerminalsService} from './agent-terminals.service';

const POLL_MS = 3000;
// As long as the closed session's line flashes then dims, in left-panel.component.scss
const CLOSED_SESSION_HIGHLIGHT_MS = 4000;
const SELECTED_LLM_CLI_KEY = 'llm-cli';
// The Claude sessions GitGud runs, resumed when it starts again
const GITGUD_CLAUDE_AGENTS_KEY = 'gitgud-claude-agents';
// Ended Claude sessions listed per worktree, the most recent first
const ENDED_SESSIONS_PER_WORKTREE = 10;

// LLM CLIs, by the name of their program or script
const LLM_CLIS = ['claude', 'codex', 'gemini', 'qwen', 'aider', 'opencode', 'crush', 'goose', 'cursor-agent', 'copilot', 'amp'];

export interface TranscriptSearch {
  results: {session: LlmSession; worktreePath: string; found: TranscriptMatch}[];
  isSearching: boolean;
}

@Injectable({providedIn: 'root'})
export class LlmSessionsService {

  private currentRepo = inject(CurrentRepoStore);
  private toast = inject(ToastService);
  private agentTerminals = inject(AgentTerminalsService);

  private claudeConfigDir = (() => {
    const env = window.tauri.process.env as Record<string, string | undefined>;
    return env['CLAUDE_CONFIG_DIR'] ?? (env['HOME'] ?? env['USERPROFILE']) + '/.claude';
  })();
  private claudeSessionsDir = `${this.claudeConfigDir}/sessions`;

  /** Whether sessions holds a first reading, rather than its initial empty list */
  hasReadSessions = signal(false);
  /** The LLM consoles running, the oldest started first */
  sessions: Signal<LlmSession[]> = toSignal(interval(POLL_MS).pipe(
    startWith(0),
    switchMap(() => from(this.readSessions().catch(() => []))),
    tap(() => this.hasReadSessions.set(true)),
  ), {initialValue: []});

  /** The running Claude sessions' subagents: those working, and those done in a worktree, until it's removed */
  subagents = toSignal(toObservable(this.sessions).pipe(
    switchMap(running => from(this.readSubagents(running).catch((): LlmSession[] => []))),
  ), {initialValue: []});

  /** The sessions open in each worktree, by worktree path */
  byWorktree = computed(() => llmSessionsByWorktree(this.sessions(), this.currentRepo.worktrees().map(w => w.path)));

  // Read again when a worktree comes or goes, or a session starts or ends
  private endedSessionsSource = computed(() => JSON.stringify({
    worktreePaths: this.currentRepo.worktrees().map(w => w.path),
    runningSessionIds: this.sessions().map(session => session.sessionId),
  }));
  /** The Claude sessions that ran in each worktree and ended, by worktree path */
  endedByWorktree = toSignal(toObservable(this.endedSessionsSource).pipe(
    switchMap(() => from(this.readEndedSessions())),
  ), {initialValue: new Map<string, LlmSession[]>()});

  /** Claude's title of each session, by session id; read again when its transcript changes */
  titles = signal(new Map<string, string>());
  // The transcripts' modification time when their title was read, by path
  private titleReadMtimes = new Map<string, number>();

  /** The LLM CLIs found on PATH */
  installedClis = toSignal(from(window.tauri.findPrograms(LLM_CLIS).catch((): string[] => [])), {initialValue: []});
  /** The CLI a new agent starts with: the last one started, else Claude */
  selectedCli = linkedSignal(() => {
    const installed = this.installedClis();
    return [localStorage.getItem(SELECTED_LLM_CLI_KEY), 'claude'].find(cli => cli && installed.includes(cli)) ?? installed[0];
  });

  /** The session shown in the agent view */
  openedSession = signal<LlmSession | undefined>(undefined);
  /** The session whose view just closed: its line in the Agents section flashes, then slowly dims */
  closedSession = signal<LlmSession | undefined>(undefined);
  private clearClosedSessionTimeout?: ReturnType<typeof setTimeout>;
  /** The opened session as last seen: its name, whether it works, or that it ended */
  openedSessionNow = linkedSignal<{opened?: LlmSession; running: LlmSession[]}, LlmSession | undefined>({
    source: () => ({opened: this.openedSession(), running: this.sessions()}),
    computation: ({opened, running}, previous) => {
      if (!opened) return undefined;
      const now = running.find(session => isSameSession(opened, session));
      const lastSeen = previous?.value && isSameSession(opened, previous.value) ? previous.value : undefined;
      return now ?? (lastSeen && {...lastSeen, isBusy: false, endedAt: lastSeen.endedAt ?? Date.now()}) ?? opened;
    },
  });

  // Until the agents of the last run are resumed, the saved ones are kept as they are
  private hasResumedAgents = signal(false);

  constructor() {
    effect(() => {
      const sessions = [...this.sessions(), ...[...this.endedByWorktree().values()].flat()];
      untracked(() => this.readTitles(sessions));
    });
    this.agentTerminals.restored.then(async ({isAppStart}) => {
      if (isAppStart) await this.resumeAgents();
      this.hasResumedAgents.set(true);
    });
    effect(() => {
      if (!this.hasResumedAgents() || !this.hasReadSessions()) return;
      const agents = gitgudClaudeAgents([...this.agentTerminals.terminals().values()], this.sessions());
      localStorage.setItem(GITGUD_CLAUDE_AGENTS_KEY, JSON.stringify(agents));
    });
    // Opening a session ends the highlight, so closing it again replays it
    effect(() => {
      if (this.openedSession()) untracked(() => this.closedSession.set(undefined));
    });
    effect(() => {
      const cli = this.selectedCli();
      if (cli) localStorage.setItem(SELECTED_LLM_CLI_KEY, cli);
    });
  }

  closeSession = () => {
    const session = this.openedSession();
    this.openedSession.set(undefined);
    if (!session) return;

    this.closedSession.set(session);
    clearTimeout(this.clearClosedSessionTimeout);
    this.clearClosedSessionTimeout = setTimeout(() => this.closedSession.set(undefined), CLOSED_SESSION_HIGHLIGHT_MS);
  };

  /** Whether the session's view just closed */
  isClosedSession = (session: LlmSession) => {
    const closed = this.closedSession();
    return !!closed && isSameSession(closed, session);
  };

  /** Runs the selected CLI in the current worktree, in a terminal in GitGud, and shows it */
  startAgent = () => {
    const cwd = this.currentRepo.cwd();
    const cli = this.selectedCli();
    if (cwd && cli) this.startAgentIn({tool: cli, cwd}, [], `Couldn't start ${cli}`);
  };

  /** Continues an ended Claude session in a terminal in GitGud, and shows it */
  resumeSession = ({cwd, sessionId}: LlmSession) => {
    if (sessionId) this.startAgentIn({tool: 'claude', cwd, sessionId}, ['--resume', sessionId], "Couldn't resume the session");
  };

  /** Runs the session's CLI with `args` in its cwd, in a terminal in GitGud, and shows it; resolves with its pid */
  startAgentIn = (session: Pick<LlmSession, 'tool' | 'cwd' | 'sessionId'>, args: string[], failureMessage: string) =>
    this.agentTerminals.start(session.tool, args, session.cwd).then(
      pid => {
        this.openedSession.set({...session, pid, isBusy: false});
        return pid;
      },
      (error: unknown) => {
        this.toast.err(`${failureMessage}: ${error}`);
        return undefined;
      },
    );

  // The Claude sessions GitGud ran when it quit, started again in the background
  private resumeAgents = async () => {
    const agents: GitgudClaudeAgent[] = JSON.parse(localStorage.getItem(GITGUD_CLAUDE_AGENTS_KEY) ?? '[]');
    await Promise.all(agents.map(async ({cwd, sessionId}) => {
      if (!await window.tauri.fs.exists(cwd).catch(() => false)) return;
      await this.agentTerminals.start('claude', ['--resume', sessionId], cwd)
        .catch((error: unknown) => this.toast.err(`Couldn't resume the agent in ${cwd}: ${error}`));
    }));
  };

  /** Whether GitGud runs the session, in a terminal it shows, rather than another terminal */
  isRunInGitgud = ({pid}: LlmSession) => pid !== undefined && this.agentTerminals.terminals().has(pid);

  private readTitles = async (sessions: LlmSession[]) => {
    const changed = (await Promise.all(sessions.map(async session => {
      const path = this.transcriptPath(session);
      if (!path || !session.sessionId) return [];
      const mtimeMs = session.endedAt ?? await window.tauri.fs.mtime(path).catch(() => 0);
      return this.titleReadMtimes.get(path) === mtimeMs ? [] : [{sessionId: session.sessionId, path, mtimeMs}];
    }))).flat();
    if (!changed.length) return;

    const titles = await window.tauri.transcriptTitles(changed.map(({path}) => path)).catch(() => []);
    changed.forEach(({path, mtimeMs}) => this.titleReadMtimes.set(path, mtimeMs));
    const found = changed.flatMap(({sessionId}, i) => titles[i] ? [[sessionId, titles[i]] as const] : []);
    if (found.length) this.titles.update(titlesById => new Map([...titlesById, ...found]));
  };

  /** Claude's title of the session, if it has one yet */
  titleOf = ({sessionId}: LlmSession) => sessionId ? this.titles().get(sessionId) : undefined;

  /** Claude Code's transcript of the session, undefined for other CLIs */
  transcriptPath = ({cwd, startCwd, sessionId, transcriptPath}: LlmSession) =>
    transcriptPath ?? (sessionId ? `${this.projectDir(startCwd ?? cwd)}/${sessionId}.jsonl` : undefined);

  /** The Claude sessions of the repo's worktrees whose prompts or answers hold `query`, the most recent first,
   * growing as they're found; `isSearching` until all were */
  searchTranscripts = (query: string) => new Observable<TranscriptSearch>(subscriber => {
    const worktreePathOfDir = new Map(this.currentRepo.worktrees().map(({path}) => [this.projectDir(path), path]));
    let results: TranscriptSearch['results'] = [];
    let sentCount: number | undefined = undefined;
    // Matches may come after the count: done once all came
    const emit = () => {
      const isSearching = sentCount === undefined || results.length < sentCount;
      subscriber.next({results, isSearching});
      if (!isSearching) subscriber.complete();
    };
    emit();
    window.tauri.searchTranscripts([...worktreePathOfDir.keys()], query, found => {
      const dir = found.path.slice(0, found.path.lastIndexOf('/'));
      const sessionId = found.path.slice(dir.length + 1, -'.jsonl'.length);
      const worktreePath = worktreePathOfDir.get(dir)!;
      const running = this.sessions().find(session => session.sessionId === sessionId);
      const session: LlmSession = running ?? {tool: 'claude', cwd: worktreePath, sessionId, isBusy: false, endedAt: found.modifiedMs};
      results = [...results, {session, worktreePath, found}].sort((a, b) => b.found.modifiedMs - a.found.modifiedMs);
      emit();
    }).catch(() => 0).then(count => {
      sentCount = count;
      emit();
    });
  });

  private projectDir = (cwd: string) => `${this.claudeConfigDir}/projects/${claudeProjectDirName(cwd)}`;

  private async readEndedSessions() {
    const runningSessionIds = new Set(this.sessions().map(session => session.sessionId));
    const endedByWorktree = new Map<string, LlmSession[]>();
    for (const {path} of this.currentRepo.worktrees()) {
      const projectDir = this.projectDir(path);
      const sessionIds = (await window.tauri.fs.readdir(projectDir).catch((): string[] => []))
        .filter(file => file.endsWith('.jsonl'))
        .map(file => file.slice(0, -'.jsonl'.length))
        .filter(sessionId => !runningSessionIds.has(sessionId));
      const sessions = await Promise.all(sessionIds.map(async (sessionId): Promise<LlmSession> =>
        ({tool: 'claude', cwd: path, sessionId, isBusy: false, endedAt: await window.tauri.fs.mtime(`${projectDir}/${sessionId}.jsonl`).catch(() => 0)})));
      endedByWorktree.set(path, sessions.sort((a, b) => b.endedAt! - a.endedAt!).slice(0, ENDED_SESSIONS_PER_WORKTREE));
    }
    return endedByWorktree;
  }

  private async readSessions() {
    const consoles = llmConsoles(await window.tauri.findProcesses(LLM_CLIS));
    return Promise.all(consoles.map(async ({pid, name, cwd}): Promise<LlmSession> =>
      ({tool: name, cwd, pid, isBusy: false, ...name === 'claude' ? await this.readClaudeStatus(pid) : undefined})));
  }

  // Claude Code writes them next to the parent's transcript: subagents/agent-<id>.jsonl, and its .meta.json
  private async readSubagents(running: LlmSession[]) {
    const worktreePaths = new Set(this.currentRepo.worktrees().map(worktree => worktree.path));
    const parents = running.filter((session): session is LlmSession & {sessionId: string} => session.tool === 'claude' && !!session.sessionId);
    const subagents = await Promise.all(parents.map(async parent => {
      const dir = `${this.projectDir(parent.startCwd ?? parent.cwd)}/${parent.sessionId}/subagents`;
      const metaFiles = (await window.tauri.fs.readdir(dir).catch((): string[] => [])).filter(file => file.endsWith('.meta.json'));
      return Promise.all(metaFiles.map(async file => {
        const agentId = file.slice(0, -'.meta.json'.length);
        const json = await window.tauri.fs.readFile(`${dir}/${file}`).catch(() => undefined);
        return json === undefined ? undefined : parseSubagent(json, parent, agentId, `${dir}/${agentId}.jsonl`);
      }));
    }));
    return subagents.flat().filter((session): session is LlmSession => {
      const worktreePath = session?.subagent?.worktreePath;
      return session?.subagent?.status === 'working' || !!worktreePath && worktreePaths.has(worktreePath);
    });
  }

  private readClaudeStatus(pid: number) {
    return window.tauri.fs.readFile(`${this.claudeSessionsDir}/${pid}.json`).then(parseClaudeStatus, () => undefined);
  }
}
