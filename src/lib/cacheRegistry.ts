const resetters: Array<() => void> = [];

export function registerCacheReset(fn: () => void): void {
  resetters.push(fn);
}

export function resetRegisteredCaches(): void {
  for (const fn of resetters) fn();
}
