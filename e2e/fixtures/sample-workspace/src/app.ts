import { GREETING, add } from './math';

export function runFixtureApp(): string {
  const sum = add(20, 22);
  return `${GREETING}:${sum}`;
}
