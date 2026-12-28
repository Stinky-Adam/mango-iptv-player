export interface Login {
  url: string;
  username: string;
  password: string;
}

const URL_START = /https?:\/\/\S+/i;
const value = (names: string) => new RegExp(`\\b(?:${names})\\s*[:=]\\s*(\\S+)`, "i");
const ADDRESS = value("host|server|portal|dns|url|address");
const USERNAME = value("user ?name|user|login");
const PASSWORD = value("pass ?word|pass|pwd");

/**
 * Finds a login in something that was pasted: a long link with the login in it, or a message with
 * the address, username and password.
 */
export function findLogin(text: string): Login | undefined {
  const link = URL_START.exec(text)?.[0];
  if (link) {
    try {
      const url = new URL(link);
      const username = url.searchParams.get("username");
      const password = url.searchParams.get("password");
      if (username && password) {
        const folder = url.pathname.slice(0, url.pathname.lastIndexOf("/"));
        return { url: url.origin + folder, username, password };
      }
    } catch {
      // Not a real address. It may still be a message with everything in it.
    }
  }
  const username = USERNAME.exec(text)?.[1];
  const password = PASSWORD.exec(text)?.[1];
  const address = link ?? ADDRESS.exec(text)?.[1];
  return username && password && address ? { url: address, username, password } : undefined;
}
