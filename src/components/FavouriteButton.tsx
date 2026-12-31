interface Props {
  favourite: boolean;
  onChange: (favourite: boolean) => void;
}

export function FavouriteButton({ favourite, onChange }: Props) {
  return (
    <button
      className="favourite"
      aria-label="Favourite"
      aria-pressed={favourite}
      title={favourite ? "Remove from favourites" : "Add to favourites"}
      onClick={() => onChange(!favourite)}
    >
      {favourite ? "★" : "☆"}
    </button>
  );
}
