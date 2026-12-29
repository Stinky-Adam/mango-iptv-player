import { Settings, showsHomeRow } from "../models/settings";

type PartOfDay = "morning" | "afternoon" | "evening" | "night";

function getPartOfDay(date: Date): PartOfDay {
  const hour = date.getHours();
  if (hour < 5) return "night";
  if (hour < 12) return "morning";
  return hour < 18 ? "afternoon" : "evening";
}

/** The title of the home page. */
export function getGreeting(settings: Settings, date = new Date()): string {
  if (!showsHomeRow(settings, "greeting")) return "Home";
  const name = settings.first_name ? `, ${settings.first_name}` : "";
  if (date.getMonth() === 0 && date.getDate() === 1) return `Happy New Year${name}`;
  const part = getPartOfDay(date);
  return part === "night" ? `Still up${name}?` : `Good ${part}${name}`;
}

const QUESTIONS: Record<PartOfDay, string[]> = {
  morning: ["What do you want to watch today?", "What's on with breakfast?", "Something to start the day with?"],
  afternoon: ["What do you want to watch today?", "Time for a break?", "What are you in the mood for?"],
  evening: ["What do you want to watch tonight?", "Movie night, or something live?", "What are you in the mood for?"],
  night: ["One more episode?", "Something to fall asleep to?", "What do you want to watch?"],
};

/** The ones that suit the moment. */
export function getQuestions(date = new Date()): string[] {
  const part = getPartOfDay(date);
  const day = date.getDay();
  const questions = [...QUESTIONS[part]];
  if (part === "evening" && day === 5) questions.push("It's Friday. What are we watching?");
  if (part !== "night" && (day === 6 || day === 0)) questions.push("It's the weekend. Time for a movie?");
  return questions;
}

/** Such as "3 hours ago". */
export function formatAge(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  const say = (count: number, what: string) => `${count} ${what}${count === 1 ? "" : "s"} ago`;
  if (minutes < 1) return "just now";
  if (minutes < 60) return say(minutes, "minute");
  if (minutes < 48 * 60) return say(Math.floor(minutes / 60), "hour");
  return say(Math.floor(minutes / 1440), "day");
}
