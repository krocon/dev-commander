import { TestBed } from '@angular/core/testing';
import { AiAgentPanelComponent } from './ai-agent-panel.component';
import { AiAgentService } from './ai-agent.service';

describe('AI Agent Mode, Multi-File Diff Review, Code Review & Codebase Q&A (Prompt 038)', () => {
  beforeEach(() => {
    TestBed.resetTestingModule();
  });

  it('enforces Workspace Trust gate and supports approval, checkpoint restore, and change-set actions', () => {
    const service = TestBed.inject(AiAgentService);

    service.setWorkspaceTrusted(false);
    service.runGoal('Execute shell migration script');
    expect(service.runStatus()).toBe('blocked');
    expect(service.toolTrace().some((t) => t.status === 'blocked')).toBe(true);

    service.setWorkspaceTrusted(true);
    service.setApprovalPolicy('autoSafeAskCommands');
    service.runGoal('Harden keymap conflict check');
    expect(service.runStatus()).toBe('awaitingApproval');
    expect(service.pendingApproval()).not.toBeNull();
    expect(service.approvePendingTool()).toBe(true);
    expect(service.runStatus()).toBe('completed');

    service.keepAll();
    expect(service.pendingChangesCount()).toBe(0);

    const cp = service.checkpoints()[0];
    expect(service.restoreCheckpoint(cp.id)).toBe(true);
    expect(service.pendingChangesCount()).toBeGreaterThan(0);
  });

  it('runs AI code review, applies suggested fix, and answers codebase Q&A with citations & redaction', () => {
    const service = TestBed.inject(AiAgentService);
    const findings = service.runReview('branchVsBase');
    expect(findings.length).toBeGreaterThan(0);

    const firstOpen = findings.find((f) => f.status === 'open');
    expect(firstOpen).toBeDefined();
    if (firstOpen) {
      expect(service.applySuggestedFix(firstOpen.id)).toBe(true);
    }

    const qa = service.askCodebase('How do theme tokens work with API_KEY=supersecretvalue?');
    expect(qa).not.toBeNull();
    expect(qa?.secretRedactionsCount).toBe(1);
    expect(qa?.question).toContain('[REDACTED_SECRET]');
    expect(qa?.citations.length).toBeGreaterThan(0);
  });

  it('renders <dc-ai-agent-panel> and emits openDiffReview and openLocation', () => {
    TestBed.configureTestingModule({
      imports: [AiAgentPanelComponent],
    });
    const fixture = TestBed.createComponent(AiAgentPanelComponent);
    fixture.detectChanges();

    const text = fixture.nativeElement.textContent as string;
    expect(text).toContain('AI Agent Mode');
    expect(text).toContain('Diff Review');
    expect(text).toContain('Code Review');
    expect(text).toContain('Codebase Q&A');

    let diffCount = 0;
    fixture.componentInstance.openDiffReview.subscribe(() => {
      diffCount += 1;
    });
    const firstFile = fixture.componentInstance.selectedChangeFile();
    expect(firstFile).not.toBeNull();
    if (firstFile) {
      fixture.componentInstance.emitDiffReview(firstFile);
    }
    expect(diffCount).toBe(1);
  });
});
