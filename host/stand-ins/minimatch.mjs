// Glob patterns for paths of this system, like the package "minimatch".
import picomatch from 'picomatch';

export default function minimatch(path, pattern, { dot = false } = {}) {
  const parts = process.platform === 'win32' ? path.replaceAll('\\', '/') : path;
  return picomatch.isMatch(parts, pattern, { dot });
}
export { minimatch };
