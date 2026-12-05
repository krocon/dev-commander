import { TestBed } from '@angular/core/testing';
import { ServicesPanelComponent } from './services-panel.component';
import { WorkbenchServicesStore } from './services-panel.service';

describe('Services, Tasks, Ports, Profiles & Notifications (Prompt 030)', () => {
  it('controls services/tasks lifecycle and syncs listening ports', () => {
    const store = TestBed.inject(WorkbenchServicesStore);
    const devServer = store.tasks().find((t) => t.port === 1460);
    expect(devServer?.status).toBe('running');

    if (devServer) {
      store.stop(devServer.id);
      expect(store.tasks().find((t) => t.id === devServer.id)?.status).toBe('stopped');
      expect(store.ports().some((p) => p.port === 1460)).toBe(false);

      store.restart(devServer.id);
      expect(store.tasks().find((t) => t.id === devServer.id)?.status).toBe('running');
      expect(store.ports().some((p) => p.port === 1460)).toBe(true);
    }

    expect(store.stopPort(3000)).toBe(true);
    expect(store.ports().some((p) => p.port === 3000)).toBe(false);
    expect(store.refresh().length).toBeGreaterThan(0);
  });

  it('switches IDE profiles, named layout presets, and notifications with DND', () => {
    const store = TestBed.inject(WorkbenchServicesStore);
    expect(store.profiles().map((p) => p.name)).toEqual([
      'Default',
      'Fullstack TypeScript',
      'Rust Systems',
      'Minimal',
    ]);
    expect(store.layouts().map((l) => l.name)).toEqual([
      'Coding Focus',
      'Debugging',
      'Git Review',
      'Database & API',
    ]);

    const rustProfile = store.activateProfile('rust-systems');
    expect(rustProfile?.name).toBe('Rust Systems');
    expect(store.activeLayoutId()).toBe('debugging');

    const gitReview = store.activateLayout('git-review');
    expect(gitReview?.name).toBe('Git Review');

    store.setDoNotDisturb(true);
    const record = store.pushNotification({
      title: 'Build Failed',
      message: 'TypeScript error in app.ts',
      severity: 'error',
      source: 'Compiler',
    });
    expect(record.suppressedByDnd).toBe(true);

    store.setSeverityFilter('error');
    expect(store.filteredNotifications().some((n) => n.id === record.id)).toBe(true);

    store.markAllRead();
    expect(store.unreadCount()).toBe(0);

    store.clearAll();
    expect(store.notifications().length).toBe(0);
  });

  it('renders <dc-services-panel> including LightEdit indicator', () => {
    TestBed.configureTestingModule({
      imports: [ServicesPanelComponent],
    });
    const fixture = TestBed.createComponent(ServicesPanelComponent);
    fixture.componentRef.setInput('lightEditMode', true);
    fixture.componentRef.setInput('lightEditFileName', '/tmp/notes.md');
    fixture.detectChanges();

    const text = fixture.nativeElement.textContent as string;
    expect(text).toContain('Services & Workspace');
    expect(text).toContain('LightEdit: notes.md');
    expect(text).toContain('DND Off');
  });

  it('emits notificationAction when clicking Open Browser and portOpenRequested for a port', () => {
    TestBed.configureTestingModule({
      imports: [ServicesPanelComponent],
    });
    const fixture = TestBed.createComponent(ServicesPanelComponent);
    fixture.componentRef.setInput('initialTab', 'notifications');
    fixture.detectChanges();

    const emittedActions: string[] = [];
    fixture.componentInstance.notificationAction.subscribe((record) => {
      emittedActions.push(record.actionCommandId ?? '');
    });

    const host = fixture.nativeElement as HTMLElement;
    const openBrowserBtn = Array.from(host.querySelectorAll('button')).find((btn) =>
      btn.textContent?.includes('Open Browser'),
    );
    expect(openBrowserBtn).toBeTruthy();
    openBrowserBtn?.click();
    fixture.detectChanges();

    expect(emittedActions).toEqual(['services.openPort.1460']);
    const store = TestBed.inject(WorkbenchServicesStore);
    expect(store.notifications().find((n) => n.id === 'notif-1')?.read).toBe(true);

    fixture.componentInstance.activeTab.set('ports');
    fixture.detectChanges();

    const emittedPorts: number[] = [];
    fixture.componentInstance.portOpenRequested.subscribe((portItem) => {
      emittedPorts.push(portItem.port);
    });

    const openPortBtn = Array.from(host.querySelectorAll('button')).find((btn) =>
      btn.textContent?.includes('Open :1460'),
    );
    expect(openPortBtn).toBeTruthy();
    openPortBtn?.click();
    expect(emittedPorts).toEqual([1460]);
  });
});
