import { useState } from "react";
import { Button } from "@/components/Button";
import { Keys } from "@/components/Keys";
import { configureDesktopShortcut, errorMessage } from "@/lib/commands";

export function DesktopShortcut({ shortcut }: { shortcut: string | null }) {
  const [pending, setPending] = useState(false);
  const [error, setError] = useState<string | null>(null);

  return (
    <div>
      <div className="flex items-center gap-3">
        {shortcut && <Keys accelerator={shortcut} />}
        <Button
          disabled={pending}
          onClick={async () => {
            setPending(true);
            setError(null);
            try {
              await configureDesktopShortcut();
            } catch (caught) {
              setError(errorMessage(caught));
            } finally {
              setPending(false);
            }
          }}
        >
          {pending ? "Waiting for desktop…" : shortcut ? "Change in desktop settings" : "Set up global shortcut"}
        </Button>
      </div>
      {error && <p role="alert" className="mt-2 text-[12px] text-stop">{error}</p>}
    </div>
  );
}
