import { useEffect, useRef, useState } from "react";
import { getCurrentWebview } from "@tauri-apps/api/webview";
import { PICTURES } from "../components/GameDetailsDialog";

const isPicture = (path: string) =>
  PICTURES.some((ending) => path.toLowerCase().endsWith(`.${ending}`));

/**
 * Dropping a picture from Explorer on a game makes it the cover. Returns the
 * game the picture is hovering over.
 */
export function useDroppedCovers(
  onCover: (gameId: number, picture: string) => void,
  onError: (message: string) => void,
): number | null {
  const [target, setTarget] = useState<number | null>(null);
  const handlers = useRef({ onCover, onError });
  handlers.current = { onCover, onError };

  useEffect(() => {
    const gameAt = (position: { x: number; y: number }): number | null => {
      const scale = window.devicePixelRatio || 1;
      const id = document
        .elementFromPoint(position.x / scale, position.y / scale)
        ?.closest<HTMLElement>("[data-game-id]")?.dataset.gameId;
      return id ? Number(id) : null;
    };

    const unlisten = getCurrentWebview().onDragDropEvent(({ payload }) => {
      if (payload.type === "leave") {
        setTarget(null);
      } else if (payload.type === "drop") {
        setTarget(null);
        const game = gameAt(payload.position);
        const picture = payload.paths.find(isPicture);
        if (game !== null && picture) handlers.current.onCover(game, picture);
        else if (game !== null)
          handlers.current.onError("Drop a JPG, PNG or WebP picture to use it as the cover.");
      } else {
        setTarget(gameAt(payload.position));
      }
    });
    return () => {
      void unlisten.then((stop) => stop());
    };
  }, []);

  return target;
}
