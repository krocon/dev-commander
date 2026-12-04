import { TestBed } from '@angular/core/testing';
import { DebugPanelComponent } from './debug-panel.component';
import { DebugLocationEvent, resolveBreakpointKind } from './debug.models';
import {
  BrowserDebugBackendFake,
  DEBUG_BACKEND_API,
  DEFAULT_DEBUG_PROGRAM,
  DebugService,
  interpolateLogpointMessage,
  matchesHitConditionExpression,
} from './debug.service';

describe('Integrated Debugger DAP Frontend (Prompt 025)', () => {
  it('evaluates hit-count conditions, logpoint interpolation, and breakpoint kinds', () => {
    expect(matchesHitConditionExpression(3, '>= 3')).toBe(true);
    expect(matchesHitConditionExpression(2, '>= 3')).toBe(false);
    expect(matchesHitConditionExpression(4, '% 2')).toBe(true);
    expect(matchesHitConditionExpression(3, '% 2')).toBe(false);

    const rendered = interpolateLogpointMessage('User={user.name} total={total}', (key) => {
      if (key === 'user.name') {
        return '"Ada"';
      }
      if (key === 'total') {
        return '64.8';
      }
      return null;
    });
    expect(rendered).toBe('User="Ada" total=64.8');

    expect(
      resolveBreakpointKind({
        id: 'bp-x',
        filePath: DEFAULT_DEBUG_PROGRAM,
        line: 5,
        enabled: true,
        verified: true,
        hitCount: 0,
        logMessage: 'Hello {x}',
      }),
    ).toBe('logpoint');
  });

  it('runs a full simulated DAP lifecycle with stepping, breakpoint groups, inline values, variable edits, watches, and REPL', async () => {
    const fake = new BrowserDebugBackendFake();
    TestBed.configureTestingModule({
      providers: [{ provide: DEBUG_BACKEND_API, useValue: fake }],
    });
    const service = TestBed.inject(DebugService);

    await service.initialize('/workspace');
    expect(service.launchConfigs().some((e) => e.source === 'vsCode')).toBe(true);
    expect(service.selectedLaunchConfig()).not.toBeNull();

    // Start pauses at line 9 (conditional bp `user.id === 42` in Checkout Flow group).
    await service.start();
    expect(service.sessionState()).toBe('paused');
    expect(service.activeFile()).toBe(DEFAULT_DEBUG_PROGRAM);
    expect(service.activeLine()).toBe(9);
    expect(service.inlineValuesForFile(DEFAULT_DEBUG_PROGRAM).length).toBeGreaterThan(0);

    // Step into `applyDiscount` (line 2).
    await service.stepInto();
    expect(service.activeLine()).toBe(2);
    expect(service.stackFrames()[0]?.name).toBe('applyDiscount');

    // Just My Code filters out the library frame.
    const allFrameCount = service.visibleStackFrames().length;
    service.toggleHideLibraryFrames();
    expect(service.visibleStackFrames().length).toBeLessThan(allFrameCount);
    service.toggleHideLibraryFrames();

    // Step out back to `calculateTotal` (line 10), firing logpoint.
    await service.stepOut();
    expect(service.activeLine()).toBe(10);
    expect(service.consoleEntries().some((e) => e.kind === 'logpoint')).toBe(true);

    // Search locals and edit a variable value inline.
    service.setVariableSearchQuery('discounted');
    const localsScope = service.filteredScopeViews()[0];
    expect(localsScope?.variables.some((v) => v.name === 'discounted')).toBe(true);
    service.setVariableSearchQuery('');

    await service.editVariableValue(101, 'discounted', '100');
    const watchEval = await service.evaluateRepl('discounted + 5');
    expect(watchEval?.isError).toBe(false);
    expect(watchEval?.result).toBe('105');

    // Expand `user` child variables.
    await service.toggleVariableExpanded(201);
    expect(
      service
        .variablesByRef()
        .get(201)
        ?.some((v) => v.name === 'name'),
    ).toBe(true);

    // Visual Studio Breakpoint Groups & Mute All.
    const initialActive = service.activeBreakpointCount();
    await service.toggleGroup('Checkout Flow', false);
    expect(service.activeBreakpointCount()).toBeLessThan(initialActive);
    await service.muteAll(true);
    expect(service.activeBreakpointCount()).toBe(0);
    await service.muteAll(false);
    await service.toggleGroup('Checkout Flow', true);
    expect(service.activeBreakpointCount()).toBe(initialActive);

    // Stop session cleanly.
    await service.stop();
    expect(service.sessionState()).toBe('terminated');
    expect(service.activeExecutionLocation()).toBeNull();
  });

  it('renders DebugPanelComponent and emits openLocation when clicking a stack frame', async () => {
    const fake = new BrowserDebugBackendFake();
    TestBed.configureTestingModule({
      imports: [DebugPanelComponent],
      providers: [{ provide: DEBUG_BACKEND_API, useValue: fake }],
    });

    const fixture = TestBed.createComponent(DebugPanelComponent);
    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    const comp = fixture.componentInstance;
    await comp.debug.start();
    fixture.detectChanges();

    const locations: DebugLocationEvent[] = [];
    comp.openLocation.subscribe((loc) => locations.push(loc));

    const topFrame = comp.debug.stackFrames()[0];
    expect(topFrame).toBeDefined();
    if (topFrame) {
      await comp.onSelectFrame(topFrame);
    }

    expect(locations.length).toBe(1);
    expect(locations[0]?.filePath).toBe(DEFAULT_DEBUG_PROGRAM);
    expect(locations[0]?.line).toBe(9);
  });
});
