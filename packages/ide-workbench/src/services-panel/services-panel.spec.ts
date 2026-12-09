import { signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { DESKTOP_RUNTIME } from '@dev-commander/ui-kit';
import { ServicesPanelComponent } from './services-panel.component';
import { WorkbenchServicesStore } from './services-panel.service';
import {
  BackendProfileStoreState,
  WORKBENCH_SERVICES_BACKEND_API,
  WorkbenchServicesBackendApi,
} from './services-panel.models';

function createFakeServicesBackend(): {
  backend: WorkbenchServicesBackendApi;
  savedStates: BackendProfileStoreState[];
} {
  const savedStates: BackendProfileStoreState[] = [];
  const storeState: BackendProfileStoreState = {
    activeProfileId: 'default',
    activeLayoutId: 'coding-focus',
    profiles: [
      {
        id: 'default',
        name: 'Default',
        description: 'Balanced IDE profile',
        builtin: true,
        ideThemeId: 'darcula',
        editorSchemeId: 'darcula',
        iconThemeId: 'dc-default',
        keymapProfile: 'webstorm',
        layoutPresetId: 'coding-focus',
        formatOnSave: true,
        activeToolWindows: ['project', 'terminal'],
      },
      {
        id: 'rust-systems',
        name: 'Rust Systems',
        description: 'Cargo & rust-analyzer focus',
        builtin: true,
        ideThemeId: 'darcula',
        editorSchemeId: 'darcula',
        iconThemeId: 'dc-default',
        keymapProfile: 'webstorm',
        layoutPresetId: 'debugging',
        formatOnSave: true,
        activeToolWindows: ['project', 'debug'],
      },
    ],
    layouts: [
      {
        id: 'coding-focus',
        name: 'Coding Focus',
        description: 'Maximum editor space',
        builtin: true,
        leftDockOpen: true,
        leftToolId: 'project',
        rightDockOpen: false,
        rightToolId: 'ai',
        bottomDockOpen: false,
        bottomToolId: 'terminal',
        editorSplits: 1,
      },
      {
        id: 'debugging',
        name: 'Debugging',
        description: 'Debug console and stack frames',
        builtin: true,
        leftDockOpen: true,
        leftToolId: 'project',
        rightDockOpen: false,
        rightToolId: 'ai',
        bottomDockOpen: true,
        bottomToolId: 'debug',
        editorSplits: 1,
      },
    ],
  };

  const backend: WorkbenchServicesBackendApi = {
    loadTasks: async () => [
      {
        id: 'task-fixture-api',
        label: 'Fixture API Server',
        command: 'node',
        args: ['server.mjs'],
        cwd: '/tmp/ws',
        group: 'service',
        source: '.dev-commander/tasks.json',
        isBackground: true,
        status: 'running',
        pid: 8842,
        port: 4820,
        logs: ['Listening on 127.0.0.1:4820'],
      },
    ],
    detectListeningPorts: async () => [
      {
        port: 4820,
        protocol: 'TCP',
        address: '127.0.0.1',
        pid: 8842,
        processName: 'node',
        url: 'http://127.0.0.1:4820',
        serviceLabel: 'Fixture API Server',
        state: 'listening',
      },
    ],
    loadProfiles: async () => storeState,
    saveProfiles: async (state) => {
      savedStates.push(state);
      return state;
    },
  };

  return { backend, savedStates };
}

describe('Services, Tasks, Ports, Profiles & Notifications (Backend-Driven Behavior)', () => {
  beforeEach(() => {
    TestBed.resetTestingModule();
  });

  it('hydrates real tasks, ports, and profiles from backend and persists profile switches', async () => {
    const { backend, savedStates } = createFakeServicesBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: WORKBENCH_SERVICES_BACKEND_API, useValue: backend },
      ],
    });

    const store = TestBed.inject(WorkbenchServicesStore);
    expect(store.tasks()).toEqual([]);
    expect(store.ports()).toEqual([]);

    await store.hydrateWorkspace('/tmp/ws');
    expect(store.tasks().map((t) => t.id)).toEqual(['task-fixture-api']);
    expect(store.ports().map((p) => p.port)).toEqual([4820]);

    const rustProfile = store.activateProfile('rust-systems');
    expect(rustProfile?.name).toBe('Rust Systems');
    expect(store.activeLayoutId()).toBe('debugging');
    await Promise.resolve();
    expect(savedStates.length).toBeGreaterThanOrEqual(1);
    expect(savedStates[savedStates.length - 1]?.activeProfileId).toBe('rust-systems');
  });

  it('manages notification DND suppression, severity filters, unread counts, and clearing', () => {
    const { backend } = createFakeServicesBackend();
    TestBed.configureTestingModule({
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: WORKBENCH_SERVICES_BACKEND_API, useValue: backend },
      ],
    });

    const store = TestBed.inject(WorkbenchServicesStore);
    store.setDoNotDisturb(true);
    const record = store.pushNotification({
      title: 'Build Failed',
      message: 'TypeScript error in app.ts',
      severity: 'error',
      source: 'Compiler',
    });
    expect(record.suppressedByDnd).toBe(true);
    expect(store.unreadCount()).toBe(1);

    store.setSeverityFilter('error');
    expect(store.filteredNotifications().map((n) => n.id)).toEqual([record.id]);

    store.markAllRead();
    expect(store.unreadCount()).toBe(0);

    store.clearAll();
    expect(store.notifications()).toEqual([]);
  });

  it('renders <dc-services-panel> with LightEdit mode and emits notificationAction & portOpenRequested', async () => {
    const { backend } = createFakeServicesBackend();
    TestBed.configureTestingModule({
      imports: [ServicesPanelComponent],
      providers: [
        { provide: DESKTOP_RUNTIME, useValue: signal(true).asReadonly() },
        { provide: WORKBENCH_SERVICES_BACKEND_API, useValue: backend },
      ],
    });

    const store = TestBed.inject(WorkbenchServicesStore);
    await store.hydrateWorkspace('/tmp/ws');
    const pushed = store.pushNotification({
      title: 'Fixture Server Ready',
      message: 'Listening on port 4820',
      severity: 'success',
      source: 'Tasks',
      actionLabel: 'Open Browser',
      actionCommandId: 'services.openPort.4820',
    });

    const fixture = TestBed.createComponent(ServicesPanelComponent);
    fixture.componentRef.setInput('lightEditMode', true);
    fixture.componentRef.setInput('lightEditFileName', '/tmp/notes.md');
    fixture.componentRef.setInput('initialTab', 'notifications');
    fixture.detectChanges();

    const host = fixture.nativeElement as HTMLElement;
    expect(host.textContent).toContain('Services & Workspace');
    expect(host.textContent).toContain('LightEdit: notes.md');

    const emittedActions: string[] = [];
    fixture.componentInstance.notificationAction.subscribe((rec) => {
      emittedActions.push(rec.actionCommandId ?? '');
    });
    const openBrowserBtn = Array.from(host.querySelectorAll('button')).find((btn) =>
      btn.textContent?.includes('Open Browser'),
    );
    expect(openBrowserBtn).toBeTruthy();
    openBrowserBtn?.click();
    fixture.detectChanges();

    expect(emittedActions).toEqual(['services.openPort.4820']);
    expect(store.notifications().find((n) => n.id === pushed.id)?.read).toBe(true);

    fixture.componentInstance.activeTab.set('ports');
    fixture.detectChanges();
    const emittedPorts: number[] = [];
    fixture.componentInstance.portOpenRequested.subscribe((item) => {
      emittedPorts.push(item.port);
    });
    const openPortBtn = Array.from(host.querySelectorAll('button')).find((btn) =>
      btn.textContent?.includes('Open :4820'),
    );
    expect(openPortBtn).toBeTruthy();
    openPortBtn?.click();
    expect(emittedPorts).toEqual([4820]);
  });
});
