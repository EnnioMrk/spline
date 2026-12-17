// Guard against shipping a development JSX runtime in the extension bundle.
export function devJsxRuntimeIssue(code) {
  if (/\.jsxDEV\s*\(/.test(code)) return 'contains .jsxDEV( calls';
  if (/jsx-dev-runtime/.test(code)) return 'references jsx-dev-runtime';
  if (/jsxDEV\s*=\s*void 0/.test(code)) return 'contains jsxDEV = void 0';
  if (/jsxDEV/.test(code)) return 'contains jsxDEV references';
  return null;
}

export function assertProductionBundle(code, label = 'Spline extension') {
  const issue = devJsxRuntimeIssue(code);
  if (issue) {
    throw new Error(`${label} must be a production build: ${issue}.`);
  }
  if (!/react\.element|react\.transitional\.element/.test(code)) {
    throw new Error(`${label} does not contain the production React JSX runtime marker.`);
  }
}
