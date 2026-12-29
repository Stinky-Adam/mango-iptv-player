import { Pipe, PipeTransform } from "@angular/core";
import { forThisComputer } from "./platform";

/** Texts are written for Windows. On a Mac, this gives them the Mac's words. */
@Pipe({ name: "own" })
export class OwnWordsPipe implements PipeTransform {
  transform(text: string): string {
    return forThisComputer(text);
  }
}
