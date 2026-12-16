import { useEffect, useState } from "react";
import { type Project, zero } from "../lib/zero";

// Another machine's project folders, as its zerod lists them: undefined while asked, null if it can't list them here.
export function useTheirProjects(key: string | null) {
  const [listed, setListed] = useState<{
    key: string;
    projects: Project[] | null;
  } | null>(null);
  useEffect(() => {
    if (!key) {
      return;
    }
    let mine = true;
    zero.call("projectFolders", { device: key }).then(
      (got) =>
        mine && setListed({ key, projects: (got as Project[] | null) ?? [] }),
      () => mine && setListed({ key, projects: null })
    );
    return () => {
      mine = false;
    };
  }, [key]);
  return listed?.key === key ? listed.projects : undefined;
}
