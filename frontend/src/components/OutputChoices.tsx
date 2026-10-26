import type { OutputConfig, ProfileInfo } from "../lib/types";

/// Checkboxes to choose which sheets (profiles) a table type generates.
export function OutputChoices({
  profiles,
  outputs,
  onToggle,
}: {
  profiles: ProfileInfo[];
  outputs: OutputConfig[];
  onToggle: (profile: string, enabled: boolean) => void;
}) {
  const selected = new Map(outputs.map((output) => [output.profile, output]));
  const options = profiles.filter(
    (profile) => profile.status === "active" || selected.has(profile.id),
  );
  const enabledCount = outputs.filter((output) => output.enabled).length;
  return (
    <div className="min-w-0">
      <div className="grid gap-1">
        {options.map((profile) => {
          const output = selected.get(profile.id);
          const checked = output?.enabled ?? false;
          const cannotUncheck = checked && enabledCount <= 1;
          return (
            <label
              key={profile.id}
              title={profile.description}
              className={`flex cursor-pointer items-center gap-2 rounded-md border px-2 py-1.5 text-sm text-gray-800 ${
                checked
                  ? "border-blue-200 bg-blue-50"
                  : "border-gray-200 bg-white hover:bg-gray-50"
              } ${cannotUncheck ? "cursor-not-allowed" : ""}`}
            >
              <input
                type="checkbox"
                className="h-5 w-5 shrink-0 accent-blue-700"
                checked={checked}
                disabled={cannotUncheck}
                onChange={(event) => onToggle(profile.id, event.target.checked)}
              />
              <span className="min-w-0 truncate font-medium">
                {profile.name}
                {profile.status === "archived" ? " (archivado)" : ""}
              </span>
            </label>
          );
        })}
      </div>
      {enabledCount <= 1 ? (
        <p className="mt-1 text-xs text-gray-500">
          Debe quedar al menos una hoja seleccionada.
        </p>
      ) : null}
    </div>
  );
}
