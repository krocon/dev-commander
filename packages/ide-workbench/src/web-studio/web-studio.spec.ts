import { TestBed } from '@angular/core/testing';
import { WebStudioPanelComponent } from './web-studio-panel.component';
import { WebStudioService } from './web-studio.service';

describe('Frontend Web Studio, Live Preview, DevTools & API Explorer (Prompt 039)', () => {
  beforeEach(() => {
    TestBed.resetTestingModule();
  });

  it('manages device presets, rotation, static server, and interactive component story props', () => {
    const service = TestBed.inject(WebStudioService);

    service.selectDevicePreset('iphone');
    expect(service.effectiveViewport()).toEqual({ width: 390, height: 844 });

    service.toggleRotate();
    expect(service.effectiveViewport()).toEqual({ width: 844, height: 390 });

    expect(service.toggleStaticServer()).toBe(true);
    expect(service.activePreviewUrl()).toContain('127.0.0.1:8088');

    const story = service.selectedStory();
    service.updateStoryProp(story.id, 'label', 'Ship Release');
    expect(service.selectedStory().props.find((p) => p.name === 'label')?.value).toBe(
      'Ship Release',
    );
  });

  it('supports CDP console REPL, network cURL/HTTP conversion, box model edits, and OpenAPI/GraphQL .http generation', () => {
    const service = TestBed.inject(WebStudioService);

    const replRow = service.evalConsoleExpression('location.href');
    expect(replRow?.message).toContain('localhost');

    const netRow = service.networkRows()[0];
    expect(service.buildCurlCommand(netRow)).toContain('curl -X GET');

    const node = service.selectedDomNode();
    service.updateBoxModelField(node.id, 'paddingLeft', 24);
    expect(service.selectedDomNode().boxModel.paddingLeft).toBe(24);

    const gql = service.apiEndpoints().find((ep) => ep.protocol === 'graphql');
    expect(gql).toBeDefined();
    if (gql) {
      const generated = service.generateHttpRequest(gql);
      expect(generated.method).toBe('GRAPHQL');
      expect(generated.httpFileText).toContain('query WorkspaceOverview');
    }
  });

  it('renders <dc-web-studio-panel> and emits generatedHttpRequest & openInHttpClient', () => {
    TestBed.configureTestingModule({
      imports: [WebStudioPanelComponent],
    });
    const fixture = TestBed.createComponent(WebStudioPanelComponent);
    fixture.detectChanges();

    const text = fixture.nativeElement.textContent as string;
    expect(text).toContain('Web Studio');
    expect(text).toContain('Live Preview');
    expect(text).toContain('Components');
    expect(text).toContain('DevTools');
    expect(text).toContain('API Explorer');

    let emittedHttp = 0;
    fixture.componentInstance.generatedHttpRequest.subscribe(() => {
      emittedHttp += 1;
    });
    const ep = fixture.componentInstance.studio.selectedEndpoint();
    expect(ep).not.toBeNull();
    if (ep) {
      fixture.componentInstance.generateAndEmitHttp(ep);
    }
    expect(emittedHttp).toBe(1);
  });
});
