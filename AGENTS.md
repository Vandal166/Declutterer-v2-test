Tests may delete only inside temporary folders they create. NEVER run cleanup against my real files!

## Implementation and review

When implementing changes, follow the `mattpocock-skills:implement` workflow when applicable. After implementation and the agent's own code review, use the installed CodeRabbit Codex plugin to review the task's changes before the final commit or handoff.

- Review the complete task diff, including staged, unstaged, and newly created files. Use the task's starting commit or the appropriate target branch as the comparison point when the task spans commits. Keep unrelated user changes out of the review scope where possible.
- Invoke the CodeRabbit review skill explicitly. When using its CLI, a task spanning commits and working-tree changes can be reviewed with `coderabbit review --agent --base-commit <task-start-sha> --include-untracked -c AGENTS.md`. Choose the actual comparison commit and inspect the reported scope.
- Check each CodeRabbit issue against the code, tests, and requirements. Fix credible issues within the task's scope. Skip suggestions that are incorrect, already addressed, or outside the task's scope, and briefly explain significant skipped issues in the handoff.
- Run relevant tests after fixes. Review substantive follow-up changes with CodeRabbit when useful, and avoid repeating reviews of unchanged code.
- If CodeRabbit cannot run, report the specific blocker and what remains unreviewed. Never claim a CodeRabbit review completed when it did not.

GitHub's CodeRabbit app reviews pull requests independently. When working on a PR, consider its latest review comments and verify them before making changes. Avoid requesting a duplicate full review when the existing review covers the current changes.

## Agent skills

### Issue tracker

Issues and specs are stored under `.scratch/<feature>/`. See `docs/agents/issue-tracker.md`.

### Triage labels

Use the default five triage role strings in issue files. See `docs/agents/triage-labels.md`.

### Domain docs

Single-context: glossary in `CONTEXT.md`, settled behaviour in `docs/design.md`, and decision status in `docs/declutterer-v2-decisions.md`. See `docs/agents/domain.md`.
