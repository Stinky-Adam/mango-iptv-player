/** Matches `Problem` in src-tauri/src/setup.rs */
export type Problem =
  | "address"
  | "not_found"
  | "no_answer"
  | "login"
  | "refused"
  | "ended"
  | "not_provider"
  | "empty"
  | "name"
  | "cancelled"
  | "other";

/** Matches `Failure` in src-tauri/src/setup.rs */
export interface Failure {
  problem: Problem;
  details: string;
}

export interface Explanation {
  title: string;
  advice: string;
}

/** What went wrong and what to do about it. */
export const EXPLANATIONS: Record<Problem, Explanation> = {
  address: {
    title: "That address isn't complete",
    advice: "It should look like http://example.com:8080. Copy it exactly as your provider sent it.",
  },
  not_found: {
    title: "Nothing was found at that address",
    advice: "Check it for typing mistakes, including any number after the colon. If it's right, check your internet connection.",
  },
  no_answer: {
    title: "Your provider isn't answering",
    advice: "It may be busy or down for a moment. Try again in a few minutes.",
  },
  login: {
    title: "The username or password isn't right",
    advice: "Check both for typing mistakes. Capital letters matter.",
  },
  refused: {
    title: "Your provider refused this link",
    advice: "The login in it may be wrong, or your subscription may have ended. Ask your provider for a new link.",
  },
  ended: {
    title: "This subscription isn't active",
    advice: "Your provider says it has ended or is blocked. Once that's sorted out with them, try again.",
  },
  not_provider: {
    title: "There's no TV service at that address",
    advice: "Something answered, but it isn't what the app expected. Check the address with your provider.",
  },
  empty: {
    title: "There are no channels in it",
    advice: "The playlist could be opened, but it's empty. Ask your provider for a new one.",
  },
  name: {
    title: "You already have a playlist with that name",
    advice: "Choose another name, or leave it empty.",
  },
  cancelled: { title: "", advice: "" },
  other: {
    title: "That didn't work",
    advice: "Try once more. If it keeps happening, the details below may help your provider.",
  },
};
