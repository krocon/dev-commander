import { Component, inject, input, output } from '@angular/core';
import { DevContainerItem, RemoteConnectWorkspaceRequest, SshHostItem } from './remote.models';
import { RemoteFolderPickerDialogComponent } from './remote-folder-picker-dialog.component';
import { RemoteReconnectDialogComponent } from './remote-reconnect-dialog.component';
import { RemoteSessionService } from './remote-session.service';

@Component({
  selector: 'dc-remote-workspace-dialogs',
  imports: [RemoteFolderPickerDialogComponent, RemoteReconnectDialogComponent],
  host: { style: 'display: contents' },
  template: `
    @if (folderPickerOpen()) {
      <dc-remote-folder-picker-dialog
        [open]="folderPickerOpen()"
        [sshHosts]="sshHosts()"
        [devContainers]="devContainers()"
        [localWorkspaceRoot]="localWorkspaceRoot()"
        (connectRequested)="connectRequested.emit($event)"
        (closed)="folderPickerClosed.emit()"
      />
    }
    @if (reconnectDialogOpen()) {
      <dc-remote-reconnect-dialog
        [open]="reconnectDialogOpen()"
        [targetLabel]="session.status().label"
        [reason]="session.disconnectReason()"
        [protectedDirtyBuffers]="session.status().protectedDirtyBuffers"
        [dirtyPaths]="session.disconnectedDirtyPaths()"
        [reconnecting]="session.reconnecting()"
        (reconnectRequested)="reconnectRequested.emit()"
        (disconnectRequested)="disconnectRequested.emit()"
        (closed)="reconnectClosed.emit()"
      />
    }
  `,
})
export class RemoteWorkspaceDialogsComponent {
  readonly session = inject(RemoteSessionService);

  readonly folderPickerOpen = input<boolean>(false);
  readonly reconnectDialogOpen = input<boolean>(false);
  readonly sshHosts = input<readonly SshHostItem[]>([]);
  readonly devContainers = input<readonly DevContainerItem[]>([]);
  readonly localWorkspaceRoot = input<string | null>(null);

  readonly connectRequested = output<RemoteConnectWorkspaceRequest>();
  readonly folderPickerClosed = output<void>();
  readonly reconnectRequested = output<void>();
  readonly disconnectRequested = output<void>();
  readonly reconnectClosed = output<void>();
}
