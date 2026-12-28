export enum SortType {
  alphabeticalAscending,
  alphabeticalDescending,
  provider,
  /** Only for favourites */
  userDefined,
}

export const SORT_TYPES = [
  SortType.alphabeticalAscending,
  SortType.alphabeticalDescending,
  SortType.provider,
];

export const FAVORITES_SORT_TYPES = [SortType.userDefined, ...SORT_TYPES];

export function getSortTypeText(sortType?: SortType): string {
  switch (sortType) {
    case SortType.alphabeticalAscending:
      return "A to Z";
    case SortType.alphabeticalDescending:
      return "Z to A";
    case SortType.provider:
      return "Provider's order";
    case SortType.userDefined:
      return "User Defined";
  }
  return "";
}
