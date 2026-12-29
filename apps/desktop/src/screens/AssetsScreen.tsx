import { EmptyState } from "../ui/Notice";

export const AssetsScreen = () => (
  <EmptyState title="素材はまだありません">
    <p className="note">素材を扱う Plugin を入れると、使っているファイルがここに並びます。</p>
  </EmptyState>
);
