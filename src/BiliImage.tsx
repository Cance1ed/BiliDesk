import { useState, type ImgHTMLAttributes, type ReactNode } from 'react';
import { thumbnail } from './api';

type Props = Omit<ImgHTMLAttributes<HTMLImageElement>, 'src'> & {
  src?: string;
  small?: boolean;
  fallback?: ReactNode;
};

export function BiliImage({ src, small, fallback = null, ...props }: Props) {
  const [failed, setFailed] = useState<string>();
  if (!src || failed === src) return fallback;
  const resized = small ? thumbnail(src) : src;
  const url = failed === resized ? src : resized;
  return <img {...props} key={url} referrerPolicy="no-referrer" src={url} onError={() => setFailed(url)} />;
}
