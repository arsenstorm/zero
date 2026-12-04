import { useState } from "react";
import {
  type Appearance,
  appearanceOf,
  appearances,
  setAppearance,
} from "../lib/appearance";
import { mac, shortcutKeys } from "../lib/keys";
import { restartRefused } from "../lib/settings";
import { setting, shortcutGroups } from "../lib/settingsIndex";
import { zero } from "../lib/zero";
import {
  Choice,
  Frame,
  Row,
  Section,
  TextSetting,
  useSettings,
} from "./Settings";
import { Skeleton } from "./ui/skeleton";
import { control } from "./ui/look";

// Settings › General: how this browser shows Zero, where its tasks open, and Zero's restart.
export function GeneralSettings() {
  const { settings, error, change, retry } = useSettings();
  const [appearance, setChosen] = useState<Appearance>(appearanceOf);
  const [restarting, setRestarting] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  return (
    <Frame
      title="General"
      error={error ?? refused}
      retry={error ? retry : undefined}
    >
      <Section title="Appearance">
        <Row setting="theme">
          <Choice
            label={setting("theme").title}
            value={appearance}
            choices={appearances}
            onChange={(a) => (setAppearance(a), setChosen(a))}
          />
        </Row>
      </Section>
      {!retry && (
        <Skeleton data={settings} sample={{}} label="Loading the settings">
          {(settings) => (
            <Section title="Tasks">
              <Row setting="terminalApp">
                <TextSetting
                  label={setting("terminalApp").title}
                  kept={settings.terminal ?? ""}
                  placeholder={settings.terminalApp}
                  save={(terminal) => change({ terminal })}
                />
              </Row>
            </Section>
          )}
        </Skeleton>
      )}
      {/* The Mac restarts zerod from Settings › General's Health, at once: here, zerod, on the same port. */}
      <Section title="Health">
        <Row setting="restart">
          <button
            type="button"
            disabled={restarting}
            onClick={() => (
              setRestarting(true),
              setRefused(null),
              zero
                .restart()
                .catch((e) => setRefused(restartRefused(e)))
                .finally(() => setRestarting(false))
            )}
            className={control}
          >
            Restart
          </button>
        </Row>
      </Section>
    </Frame>
  );
}

// Settings › Keyboard shortcuts: the keys from where they're bound (lib/keys.ts, the pads' formatting table).
export function ShortcutsSettings() {
  return (
    <Frame title="Keyboard shortcuts">
      {shortcutGroups.map(([section, list]) => (
        <Section key={section} title={section}>
          {list.map((s) => (
            <Row key={s.does} title={s.does}>
              <span
                className="flex shrink-0 gap-1"
                aria-label={shortcutKeys(s).join(mac ? " " : "+")}
              >
                {shortcutKeys(s).map((k, i) => (
                  <kbd
                    key={i}
                    className="min-w-6 rounded-md bg-well px-1.5 py-0.5 text-center font-sans text-xs font-medium text-ink"
                  >
                    {k}
                  </kbd>
                ))}
              </span>
            </Row>
          ))}
        </Section>
      ))}
    </Frame>
  );
}
