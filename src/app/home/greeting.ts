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

/** At any time of the day. */
const ALWAYS = [
  "What are you in the mood for?",
  "What do you want to watch?",
  "Something new, or an old favourite?",
  "A movie, a series, or something live?",
  "Got the snacks ready?",
  "The remote is all yours.",
  "Kettle on, feet up?",
  "Something funny, maybe?",
  "Fancy a good thriller?",
  "In the mood for a classic?",
  "Something you've never seen before?",
  "Pick something good.",
  "Who's choosing this time?",
  "Laugh, cry, or hide behind a cushion?",
  "Just one episode. Honest.",
  "Have you seen what's popular right now?",
  "Time to start a new series?",
  "Something short, or something epic?",
  "Any good sport on?",
  "Lights, camera, sofa.",
  "Get comfy. What's first?",
  "Your sofa called. It misses you.",
  "A true story, or pure fiction?",
  "How about a documentary?",
  "Something the whole house will like?",
  "Let's find you something good.",
  "What's next on your list?",
  "Heard about anything good lately?",
  "Action, comedy, or a bit of both?",
  "Best seat in the house: yours.",
  "Ready when you are.",
  "Can't decide? Try something popular.",
  "A movie you could watch a hundred times?",
  "Shall we skip the bit where you scroll for an hour?",
];

const QUESTIONS: Record<PartOfDay, string[]> = {
  morning: [
    "What do you want to watch today?",
    "What's on with breakfast?",
    "Something to start the day with?",
    "Tea, toast and telly?",
    "Up early? Let's put something on.",
    "The news, or something nicer?",
    "Coffee first, then what?",
    "A gentle start, or straight into the action?",
    "Something to wake you up?",
    "Cartoons count at any age.",
    "The whole day ahead. What's first?",
    "Did you miss anything last night?",
  ],
  afternoon: [
    "What do you want to watch today?",
    "Time for a break?",
    "Lunch and a show?",
    "An afternoon movie?",
    "Biscuit break?",
    "Halfway through the day. Treat yourself.",
    "Something to go with a cuppa?",
    "Got an hour to spare?",
    "Quick episode before dinner?",
    "Is it too early for a movie? Never.",
    "The jobs can wait. Can't they?",
    "Something light for the afternoon?",
  ],
  evening: [
    "What do you want to watch tonight?",
    "Movie night, or something live?",
    "What's for dinner, and what's on with it?",
    "Long day? Put your feet up.",
    "Curtains closed, lights down. What's on?",
    "Time to unwind?",
    "Popcorn, sweet or salty?",
    "Is it a one movie night, or two?",
    "Tonight's big decision: what to watch?",
    "The evening is all yours.",
    "Something to talk about tomorrow?",
    "Phone down, telly on?",
  ],
  night: [
    "One more episode?",
    "Something to fall asleep to?",
    "Can't sleep?",
    "Just the one, then bed?",
    "The best movies are on after midnight.",
    "Something scary, now that it's dark?",
    "Everyone else asleep? Your pick, then.",
    "Volume down, lights off.",
    "A midnight snack and a movie?",
    "Night owl mode: on.",
    "Tomorrow can wait a bit.",
    "Something quiet for the small hours?",
  ],
};

/** From Sunday. Not at night, as that still feels like the day before. */
const DAYS = [
  ["It's Sunday. Nowhere to be?", "A lazy Sunday movie?", "One last treat before Monday?"],
  ["It's Monday. You deserve something good.", "Monday done right: something good on."],
  ["Tuesday needs something good on.", "Nothing planned this Tuesday? Perfect."],
  ["Halfway through the week. Treat yourself.", "Midweek movie?"],
  ["Nearly Friday. Start early?", "Thursday is just Friday's warm-up."],
  ["It's Friday. What are we watching?", "Friday feeling? Put something on.", "The weekend starts here."],
  ["It's the weekend. Time for a movie?", "It's Saturday. No alarm tomorrow?", "Saturday is made for this."],
];

/** Those that suit the moment only. */
function getSpecial(date: Date): string[] {
  const day = `${date.getDate()}/${date.getMonth() + 1}`;
  if (day === "31/12") return ["One last movie this year?", "How are you seeing in the New Year?"];
  if (day === "1/1") return ["First movie of the year?", "New year, new series?"];
  if (day === "31/10") return ["Something scary for Halloween?", "Trick, treat, or horror movie?"];
  if (["24/12", "25/12", "26/12"].includes(day)) return ["Time for a Christmas movie?", "Mince pies and a movie?"];
  return [];
}

/** The ones that suit the moment, in an order that is another one every day. */
export function getQuestions(date = new Date()): string[] {
  const part = getPartOfDay(date);
  const questions = [...QUESTIONS[part], ...ALWAYS, ...getSpecial(date), ...(part === "night" ? [] : DAYS[date.getDay()])];
  const seed = date.getFullYear() * 400 + date.getMonth() * 31 + date.getDate();
  const place = (x: string) => [...x].reduce((sum, c) => (sum * 31 + c.charCodeAt(0)) % 1000003, seed);
  return questions.sort((a, b) => place(a) - place(b));
}

/** What goes before and after the title of what wasn't finished. */
export const CARRY_ON: [string, string][] = [
  ["Carry on with ", "?"],
  ["Back to ", "?"],
  ["Ready for more ", "?"],
  ["Where were we? Oh yes, ", "."],
  ["Shall we get back to ", "?"],
  ["Pick up ", " where you left off?"],
  ["", " is waiting for you."],
  ["Still thinking about ", "?"],
  ["You never finished ", "..."],
  ["How about some more ", "?"],
  ["What happens next in ", "?"],
  ["Don't leave ", " hanging."],
  ["Time to get back into ", "?"],
  ["No spoilers, but ", " isn't over yet."],
  ["Fancy a bit more ", "?"],
  ["", " won't watch itself."],
];

/** Such as "3 hours ago". */
export function formatAge(seconds: number): string {
  const minutes = Math.floor(seconds / 60);
  const say = (count: number, what: string) => `${count} ${what}${count === 1 ? "" : "s"} ago`;
  if (minutes < 1) return "just now";
  if (minutes < 60) return say(minutes, "minute");
  if (minutes < 48 * 60) return say(Math.floor(minutes / 60), "hour");
  return say(Math.floor(minutes / 1440), "day");
}
