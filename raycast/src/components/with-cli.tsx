import { Action, ActionPanel, Icon, List, openExtensionPreferences } from "@raycast/api";
import { usePromise } from "@raycast/utils";
import type { ReactNode } from "react";
import type { Cli } from "../cli/client";
import { locateCli } from "../cli/locate";

export function WithCli({ children }: { children: (cli: Cli) => ReactNode }) {
  const { data: cli, isLoading, revalidate } = usePromise(locateCli);
  if (cli) return children(cli);
  return (
    <List isLoading={isLoading}>
      {!isLoading && (
        <List.EmptyView
          icon={Icon.Download}
          title="FrameHarbor is not installed"
          description="Install the current FrameHarbor app in Applications, or the frameharbor command-line tool. Older versions do not work with this extension."
          actions={
            <ActionPanel>
              <Action title="Open Extension Preferences" icon={Icon.Gear} onAction={openExtensionPreferences} />
              <Action title="Look Again" icon={Icon.ArrowClockwise} onAction={revalidate} />
            </ActionPanel>
          }
        />
      )}
    </List>
  );
}
