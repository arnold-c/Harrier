// What a settings section last reported: an error, or a confirmation.

import { errorMessage } from "../../api/client";

export class Feedback {
  error = $state<string | null>(null);
  message = $state<string | null>(null);

  /** Runs `f`, keeping its error, or the `ok` message when it succeeds. */
  async run(f: () => Promise<unknown>, ok?: string): Promise<void> {
    try {
      await f();
      this.error = null;
      if (ok) this.message = ok;
    } catch (e) {
      this.error = errorMessage(e);
    }
  }
}
