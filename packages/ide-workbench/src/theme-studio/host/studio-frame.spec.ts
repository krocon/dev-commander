import { TestBed } from '@angular/core/testing';
import { STUDIO_FRAME } from './studio-frame';

describe('STUDIO_FRAME', () => {
  it('waits for the next picture, but not in a window nobody sees: it paints none', async () => {
    const hidden = vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    const paint = vi.spyOn(window, 'requestAnimationFrame').mockReturnValue(1);
    const next = TestBed.inject(STUDIO_FRAME);
    try {
      await new Promise<void>((done) => next(done));
      expect(paint).not.toHaveBeenCalled();
      hidden.mockReturnValue(false);
      next(() => undefined);
      expect(paint).toHaveBeenCalledOnce();
    } finally {
      hidden.mockRestore();
      paint.mockRestore();
    }
  });
});
