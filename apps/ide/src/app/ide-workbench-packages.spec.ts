/**
 * Executes the converted backend-driven behavioral specs from `packages/ide-workbench`
 * inside `@angular/build:unit-test` so they are continuously verified by `pnpm test` and CI
 * rather than remaining unexecuted outside `apps/ide`.
 */
import '../../../../packages/ide-workbench/src/ai-agent/ai-agent.spec';
import '../../../../packages/ide-workbench/src/ai-agent/agent-sessions.spec';
import '../../../../packages/ide-workbench/src/analysis/code-analysis.spec';
import '../../../../packages/ide-workbench/src/productivity/productivity.spec';
import '../../../../packages/ide-workbench/src/profiler/profiler.spec';
import '../../../../packages/ide-workbench/src/security/security-center.spec';
import '../../../../packages/ide-workbench/src/services-panel/services-panel.spec';
import '../../../../packages/ide-workbench/src/web-studio/web-studio.spec';
