import { describe, expect, it } from 'vitest';
import { add } from './math';

describe('fixture math suite', () => {
  it('adds positive numbers', () => {
    expect(add(2, 3)).toBe(5);
  });

  it('adds negative numbers', () => {
    expect(add(-4, 7)).toBe(3);
  });
});
