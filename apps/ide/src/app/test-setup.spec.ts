describe('Unit test environment', () => {
  it('provides ResizeObserver to every spec without a local stub', () => {
    expect(typeof globalThis.ResizeObserver).toBe('function');
    const observer = new ResizeObserver(() => undefined);
    expect(() => {
      observer.observe(document.body);
      observer.unobserve(document.body);
      observer.disconnect();
    }).not.toThrow();
  });
});
