import { Component, inject } from '@angular/core';
import { RemoteWorkspaceDialogsComponent } from '@dev-commander/ide-workbench/remote-dialogs';
import type { RemoteConnectWorkspaceRequest } from '@dev-commander/ide-workbench/tokens';
import { IdeWorkbenchController } from './ide-workbench.controller';
import {
  runConnectRemoteWorkspace,
  runDisconnectRemoteWorkspace,
  runReconnectRemoteWorkspace,
} from './services/workbench-remote.helper';

@Component({
  selector: 'dc-workbench-remote-dialogs',
  imports: [RemoteWorkspaceDialogsComponent],
  host: { style: 'display: contents' },
  template: `
    <dc-remote-workspace-dialogs
      [folderPickerOpen]="wb.remoteFolderPickerOpen()"
      [reconnectDialogOpen]="wb.remoteReconnectDialogOpen()"
      [sshHosts]="wb.remoteService.sshHosts()"
      [devContainers]="wb.remoteService.devContainers()"
      [localWorkspaceRoot]="wb.activeProjectRoot()"
      (connectRequested)="onConnect($event)"
      (folderPickerClosed)="wb.remoteFolderPickerOpen.set(false)"
      (reconnectRequested)="onReconnect()"
      (disconnectRequested)="onDisconnect()"
      (reconnectClosed)="wb.remoteReconnectDialogOpen.set(false)"
    />
  `,
})
export class WorkbenchRemoteDialogsComponent {
  readonly wb = inject(IdeWorkbenchController);

  onConnect(request: RemoteConnectWorkspaceRequest): void {
    void runConnectRemoteWorkspace(this.wb, request, () =>
      this.wb.tools.openSecuritySection('trust-security'),
    );
  }

  onReconnect(): void {
    void runReconnectRemoteWorkspace(this.wb);
  }

  onDisconnect(): void {
    void runDisconnectRemoteWorkspace(this.wb);
  }
}
