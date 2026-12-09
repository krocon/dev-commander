import { TestBed } from '@angular/core/testing';
import { HttpCompareResponsesEvent } from './http-client.models';
import { HttpClientPanelComponent } from './http-client-panel.component';
import {
  BrowserHttpClientFake,
  HttpClientService,
  createPresetDraft,
  evaluateHttpAssertions,
  generateCodeSnippet,
  parseCurlCommand,
  parseHttpFile,
} from './http-client.service';
import { HTTP_CLIENT_BACKEND_API } from './http-client.models';

describe('HTTP / REST & GraphQL Client (Prompt 027)', () => {
  it('parses WebStorm/VS .http documents with file vars, directives, GraphQL, and exact lines', () => {
    const doc = parseHttpFile(
      [
        '@host = http://localhost:3000',
        '',
        '### Login',
        '# @name login',
        '# @timeout 5s',
        '# @assert status == 200',
        'POST {{host}}/auth/login',
        'Content-Type: application/json',
        '',
        '{"email":"dev@devcommander.local"}',
        '',
        '### Workspace GraphQL',
        'GRAPHQL {{host}}/graphql',
        'Authorization: Bearer {{login.response.body.token}}',
        '',
        'query Workspace($v: Boolean!) { workspace { name } }',
        '',
        '{"v": true}',
      ].join('\n'),
    );

    expect(doc.variables['host']).toBe('http://localhost:3000');
    expect(doc.requests.length).toBe(2);
    expect(doc.requests[0]?.name).toBe('login');
    expect(doc.requests[0]?.title).toBe('Login');
    expect(doc.requests[0]?.timeoutMs).toBe(5000);
    expect(doc.requests[0]?.startLine).toBe(7);
    expect(doc.requests[0]?.assertions).toEqual(['status == 200']);
    expect(doc.requests[1]?.method).toBe('GRAPHQL');
    expect(doc.requests[1]?.graphqlVariables).toBe('{"v": true}');
  });

  it('supports environment switching, response chaining, redaction, cURL import, and snippets', async () => {
    const fake = new BrowserHttpClientFake();
    const envs = await fake.listEnvironments();
    expect(envs.map((e) => e.name)).toEqual(['dev', 'staging', 'prod']);

    const loginDraft = createPresetDraft('login');
    const loginRes = await fake.executeRequest(loginDraft, { environment: 'staging' });
    expect(loginRes.status).toBe(200);
    expect(loginRes.timing.tlsMs).toBeGreaterThan(0);
    expect(loginRes.assertions.every((a) => a.passed)).toBe(true);

    const projectsDraft = createPresetDraft('projects');
    const projectsRes = await fake.executeRequest(projectsDraft, { environment: 'staging' });
    expect(projectsRes.status).toBe(200);
    expect(projectsRes.finalUrl).toContain('https://staging.api.devcommander.local/api/projects');
    expect(projectsRes.body).toContain('"authenticated": true');
    expect(projectsRes.body).toContain('dc_jwt_staging_token_');

    const history = await fake.listHistory();
    const authHeader = history[0]?.requestHeaders.find(
      (h) => h.name.toLowerCase() === 'authorization',
    );
    expect(authHeader?.value).toBe('***REDACTED***');

    const imported = parseCurlCommand(
      "curl -X POST 'https://api.example.com/v1/tasks' -H 'Authorization: Bearer secret123' -H 'Content-Type: application/json' -d '{\"done\":true}'",
    );
    expect(imported.method).toBe('POST');
    expect(imported.auth.kind).toBe('bearer');
    expect(imported.auth.bearerToken).toBe('secret123');
    expect(imported.bodyMode).toBe('json');

    expect(generateCodeSnippet(imported, 'curl')).toContain('curl -X POST');
    expect(generateCodeSnippet(imported, 'fetch')).toContain('await fetch(');
    expect(generateCodeSnippet(imported, 'angularHttpClient')).toContain('inject(HttpClient)');
    expect(generateCodeSnippet(imported, 'rustReqwest')).toContain('reqwest::Client::new()');
  });

  it('evaluates passing and failing post-response assertions', () => {
    const results = evaluateHttpAssertions(
      ['status == 200', 'body.items.length > 1', 'body.missing exists'],
      {
        status: 200,
        headers: [{ name: 'Content-Type', value: 'application/json', enabled: true }],
        body: '{"items":[1,2,3]}',
        timing: { dnsMs: 1, connectMs: 2, tlsMs: 0, ttfbMs: 10, transferMs: 2, totalMs: 15 },
        totalSizeBytes: 120,
      },
    );
    expect(results[0]?.passed).toBe(true);
    expect(results[1]?.passed).toBe(true);
    expect(results[2]?.passed).toBe(false);
  });

  it('renders <dc-http-client-panel>, executes requests, and emits compareResponsesRequested', async () => {
    TestBed.configureTestingModule({
      imports: [HttpClientPanelComponent],
      providers: [{ provide: HTTP_CLIENT_BACKEND_API, useValue: new BrowserHttpClientFake() }],
    });

    const fixture = TestBed.createComponent(HttpClientPanelComponent);
    const service = TestBed.inject(HttpClientService);
    const comparedEvents: HttpCompareResponsesEvent[] = [];
    fixture.componentInstance.compareResponsesRequested.subscribe((evt) => {
      comparedEvents.push(evt);
    });

    fixture.detectChanges();
    await fixture.whenStable();
    fixture.detectChanges();

    await fixture.componentInstance.sendCurrentRequest();
    fixture.detectChanges();

    expect(service.response()?.status).toBe(200);
    expect(fixture.nativeElement.textContent).toContain('200 OK');

    fixture.componentInstance.activeResponseTab.set('timing');
    fixture.detectChanges();
    expect(fixture.nativeElement.textContent).toContain('TTFB');

    fixture.componentInstance.activeResponseTab.set('history');
    fixture.detectChanges();
    fixture.componentInstance.emitCompareTwoResponses();
    expect(comparedEvents.length).toBe(1);
    expect(comparedEvents[0]?.left.id).not.toBe(comparedEvents[0]?.right.id);
  });
});
