// A server can say itself what it wants, in the header WWW-Authenticate of an
// answer. Extensions hand it on in place of scopes, and only the provider
// knows what it means.
import { parseWWWAuthenticateHeader } from 'vs/base/common/oauth.js';
import { isAuthenticationWwwAuthenticateRequest as isChallenge } from 'vs/workbench/services/authentication/common/authentication.js';

const constraint = ({ wwwAuthenticate, fallbackScopes }) => ({ challenges: parseWWWAuthenticateHeader(wwwAuthenticate), fallbackScopes });
function check({ id, challenges }, what) {
  if (!challenges) throw new Error(`The authentication provider '${id}' does not support ${what} sessions from challenges.`);
}

export { isChallenge };
export const scopesOf = wanted => isChallenge(wanted) ? wanted.fallbackScopes ?? [] : wanted;

export async function findSessions(auth, entry, wanted, options) {
  if (!isChallenge(wanted)) return auth.$getSessions(entry.id, wanted, options);
  check(entry, 'getting');
  return auth.$getSessionsFromChallenges(entry.id, constraint(wanted), options);
}

export async function newSession(auth, entry, wanted, options) {
  if (!isChallenge(wanted)) return auth.$createSession(entry.id, wanted, options);
  check(entry, 'creating');
  return auth.$createSessionFromChallenges(entry.id, constraint(wanted), options);
}
