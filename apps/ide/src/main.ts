import { bootstrapApplication } from '@angular/platform-browser';
import { appConfig } from './app/app.config';
import { App } from './app/app';
import { isStudioWindow } from './app/theme-studio/studio-window';

const started = isStudioWindow(window)
  ? import('./app/theme-studio/studio-bootstrap').then((m) => m.bootstrapStudio(document))
  : bootstrapApplication(App, appConfig);
started.catch((err) => console.error(err));
