import { Link } from "@tanstack/react-router";
import { useCallback, useState } from "react";
import {
  type Appearance,
  appearanceOf,
  appearances,
  setAppearance,
} from "../lib/appearance";
import { mac, shortcutKeys } from "../lib/keys";
import {
  type PausedSend,
  pausedSend,
  pausedSends,
  setPausedSend,
} from "../lib/message";
import { restartRefused } from "../lib/settings";
import { setting, shortcutGroups } from "../lib/settings-index";
import { setSuggestsFiles, suggestsFiles } from "../lib/suggest";
import { withKeys } from "../lib/with-keys";
import { zero } from "../lib/zero";
import {
  AgentInternals,
  Choice,
  Frame,
  Row,
  Section,
  Switch,
  TextSetting,
  useSettings,
} from "./settings";
import { control } from "./ui/look";
import { Skeleton } from "./ui/skeleton";

// Settings › General: how this browser shows Zero and where its tasks open.
// The guard's own reload past every cache (public/guard.js: the console's /refresh, else a fresh address).
const freshPage = () =>
  window.zeroGuard ? window.zeroGuard.reload() : location.reload();

export function GeneralSettings() {
  const { settings, error, change, retry } = useSettings();
  const [appearance, setChosen] = useState<Appearance>(appearanceOf);
  const [files, setFiles] = useState(suggestsFiles);
  const suggestFiles = useCallback((on: boolean) => {
    setSuggestsFiles(on);
    setFiles(on);
  }, []);
  const [paused, setPaused] = useState(pausedSend);
  const savePaused = useCallback((choice: PausedSend) => {
    setPausedSend(choice);
    setPaused(choice);
  }, []);
  const choose = useCallback((a: Appearance) => {
    setAppearance(a);
    setChosen(a);
  }, []);
  const saveTerminal = useCallback(
    (terminal: string) => change({ terminal }),
    [change]
  );
  return (
    <Frame error={error} retry={retry} title="General">
      <Section note="Applies to this browser only." title="Look">
        <Row setting="theme">
          <Choice
            choices={appearances}
            label={setting("theme").title}
            onChange={choose}
            value={appearance}
          />
        </Row>
      </Section>
      {!retry && (
        <Skeleton data={settings} label="Loading the settings" sample={{}}>
          {(loaded) => (
            // Frame's gap between sections, as Skeleton wraps them in its own box.
            <div className="flex flex-col gap-8 md:gap-10">
              <Section note="These apply to this browser only." title="Typing">
                <Row setting="suggestFiles">
                  <Switch
                    label={setting("suggestFiles").title}
                    on={files}
                    onChange={suggestFiles}
                  />
                </Row>
                <Row setting="pausedSend">
                  <Choice
                    choices={pausedSends}
                    label={setting("pausedSend").title}
                    onChange={savePaused}
                    value={paused}
                  />
                </Row>
              </Section>
              <Section title="Terminal and keys">
                <Row setting="terminalApp">
                  <TextSetting
                    kept={loaded.terminal ?? ""}
                    label={setting("terminalApp").title}
                    placeholder={loaded.terminalApp}
                    save={saveTerminal}
                  />
                </Row>
                <Row setting="shortcuts">
                  <Link className={control} to="/settings/shortcuts">
                    Show
                  </Link>
                </Row>
              </Section>
            </div>
          )}
        </Skeleton>
      )}
    </Frame>
  );
}

// Settings › Advanced: repair (the Mac's Health: zerod restarted at once, on the same port; the page past every
// cache), then what agents do that few change.
export function AdvancedSettings() {
  const { settings, error, change, retry } = useSettings();
  const [restarting, setRestarting] = useState(false);
  const [refused, setRefused] = useState<string | null>(null);
  const restart = useCallback(() => {
    setRestarting(true);
    setRefused(null);
    zero
      .restart()
      .catch((e) => setRefused(restartRefused(e)))
      .finally(() => setRestarting(false));
  }, []);
  return (
    <Frame
      error={error ?? refused}
      retry={error ? retry : undefined}
      title="Advanced"
    >
      <Section title="Repair">
        <Row setting="restart">
          <button
            className={control}
            disabled={restarting}
            onClick={restart}
            type="button"
          >
            Restart
          </button>
        </Row>
        <Row setting="freshPage">
          <button
            aria-label="Clear cache and reload"
            className={control}
            onClick={freshPage}
            type="button"
          >
            Reload
          </button>
        </Row>
      </Section>
      {!retry && (
        <Skeleton data={settings} label="Loading the settings" sample={{}}>
          {(loaded) => <AgentInternals change={change} settings={loaded} />}
        </Skeleton>
      )}
    </Frame>
  );
}

export function ShortcutsSettings() {
  return (
    <Frame title="Keyboard shortcuts">
      {shortcutGroups.map(([section, list]) => (
        <Section key={section} title={section}>
          {list.map((s) => (
            <Row key={s.does} title={s.does}>
              <span className="flex shrink-0 gap-1">
                <span className="sr-only">
                  {shortcutKeys(s).join(mac ? " " : "+")}
                </span>
                {withKeys(shortcutKeys(s)).map(({ key, item: k }) => (
                  <kbd
                    aria-hidden
                    className="bg-well text-ink min-w-6 rounded-md px-1.5 py-0.5 text-center font-sans text-xs font-medium"
                    key={key}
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
