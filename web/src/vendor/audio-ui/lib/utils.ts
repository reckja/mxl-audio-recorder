// Written for aRec (not part of audio-ui): audio-ui's registry files import `cn` from "@/lib/utils".
// audio-ui's own version re-exports the npm package "cn"; this one uses clsx + tailwind-merge (both MIT).
import { clsx, type ClassValue } from "clsx";
import { twMerge } from "tailwind-merge";

export function cn(...inputs: ClassValue[]) {
  return twMerge(clsx(inputs));
}
