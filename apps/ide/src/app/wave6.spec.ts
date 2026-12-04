import { TestBed } from '@angular/core/testing';
import { AiAssistantService } from '@dev-commander/ide-workbench';

describe('Wave 6 Integration (016 AI Assistants/MCP)', () => {
  beforeEach(() => {
    TestBed.configureTestingModule({});
  });

  it('016: initializes AI providers, CLI agents, transparent context chips, and inline diff proposals', async () => {
    const ai = TestBed.inject(AiAssistantService);
    await ai.initialize();

    expect(ai.providers().length).toBeGreaterThanOrEqual(4);
    expect(ai.cliAgents().some((a) => a.kind === 'claudeCode')).toBe(true);
    expect(ai.cliAgents().some((a) => a.kind === 'geminiCli')).toBe(true);
    expect(ai.cliAgents().some((a) => a.kind === 'codexCli')).toBe(true);

    const proposal = await ai.generateInlineCode(
      'apps/ide/src/app/app.ts',
      'typescript',
      'export const x = 1;',
      'Add explicit return type',
    );
    expect(proposal.proposedCode.length).toBeGreaterThan(0);
    expect(proposal.originalCode).toBe('export const x = 1;');
  });
});
