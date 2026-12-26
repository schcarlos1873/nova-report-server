# NovaServer Team Protocol

This document defines the communication and workflow for the NovaServer agent team.

## Communication Cycle

All tasks must follow the standard cycle:

1. **Briefing**: The `nova-server-orchestrator` provides a briefing for a new task.
2. **Execution**: Specialized agents perform the task.
3. **Reporting**: Agents provide progress updates and a final report upon completion.

## Standards

- **Response Level**: Every significant conclusion must include a confidence level: `[Certo]`, `[Provável]`, or `[Palpite]`.
- **Language**: All communications and documentation must be in `pt-BR`.
- **No Unintended Commits**: Do not commit or push any code without explicit request.
- **Documentation**: Every major feature or change must be documented in the relevant files (README, architecture, etc.).

## Task Management

Tasks are managed using files in `.claude/team/tasks/`. Every task starts with a copy of `_TEMPLATE.md`.
